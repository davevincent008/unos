// 遍历与修改 ESTree。API 同 Yuku 的 `walk`，不同之处见 README。
import { ALIASES, CHILD_KEYS, CHILD_VISITORS, OPTIONAL_KEYS } from "./nodes.mjs";

export { CHILD_KEYS };

// 超过这个深度后改用显式栈：左结合的长链（如 `a + b + …`）没有层数上限，递归会耗尽调用栈。
const MAX_RECURSION = 200;
// 同一位置最多换几次节点。换上的节点也会访问，访问者可能一直替换自己的结果。
const MAX_REPLACEMENTS = 64;

// `visit` 等返回列表中下一项的下标，或 STOPPED。`run` 与 `settle` 返回当前位置现在占几项，或以下各值。
const STOPPED = -1;
const REVISIT = -2;
const UNCHANGED = -3;

// 访问函数要求的操作，在它返回之后执行。
const NONE = 0;
const STOP = 1;
const REMOVE = 2;
const REPLACE = 3;

const NO_KEYS = [];
const NO_HANDLERS = [];

// 模板中与 `quasis` 交替出现的字段。
const SUBSTITUTIONS = {
    __proto__: null,
    TemplateLiteral: "expressions",
    TSTemplateLiteralType: "types",
};
const isTemplate = ({ type }) => type in SUBSTITUTIONS;

const aliases = new Map(Object.entries(ALIASES).map(([name, types]) => [name, new Set(types)]));

/** @type {import("./index.d.ts").walk} */
export function walk(root, visitors) {
    assertNode(root, "walk");
    const state = {
        visitors: (Array.isArray(visitors) ? visitors : [visitors]).map(compile),
        // 各种节点的访问函数，第一次遇到时查找。
        handlers: Object.create(null),
        ctx: null,
        // 从起点到当前节点的路径是前 `depth` 项，之后的留着复用。
        frames: [],
        depth: 0,
        skipped: false,
        action: NONE,
        replacement: null,
    };
    state.ctx = new WalkContext(state);
    visit(state, root, null, null, 0);
}

class WalkContext {
    #state;

    constructor(state) {
        this.#state = state;
    }

    get #frame() {
        return this.#state.frames[this.#state.depth - 1];
    }

    get parent() {
        return parentOf(this.#state);
    }

    get key() {
        return this.#frame.key;
    }

    get index() {
        const frame = this.#frame;
        if (frame.list === null) return null;
        locate(frame);
        return frame.index;
    }

    ancestors() {
        const { frames, depth } = this.#state;
        return frames.slice(0, depth - 1).map(({ node }) => node);
    }

    skip() {
        this.#state.skipped = true;
    }

    stop() {
        this.#state.action = STOP;
    }

    replace(replacement) {
        const nodes = Array.isArray(replacement) ? [...replacement] : [replacement];
        for (const node of nodes) assertNode(node, "replace");
        const parent = this.#parent("replace");
        if (nodes.length === 0) throw new TypeError("replace: expected a node, or call remove");
        if (nodes.length > 1) {
            if (this.#frame.list === null)
                throw new TypeError("replace: several nodes need an array field");
            assertNotTemplate(parent, "replace");
        }
        this.#state.action = REPLACE;
        this.#state.replacement = nodes;
    }

    remove() {
        const parent = this.#parent("remove");
        const { list, key } = this.#frame;
        if (list !== null) assertNotTemplate(parent, "remove");
        else if (!OPTIONAL_KEYS[parent.type]?.includes(key))
            throw new TypeError(`remove: '${key}' of ${parent.type} cannot be omitted`);
        this.#state.action = REMOVE;
    }

    insertBefore(sibling) {
        const frame = this.#listFrame("insertBefore", sibling);
        frame.list.splice(frame.index++, 0, sibling);
    }

    insertAfter(sibling) {
        const frame = this.#listFrame("insertAfter", sibling);
        frame.list.splice(frame.index + 1, 0, sibling);
    }

    #parent(operation) {
        const { parent } = this;
        if (parent === null) throw new TypeError(`${operation}: the walk root cannot be changed`);
        return parent;
    }

    #listFrame(operation, sibling) {
        assertNode(sibling, operation);
        const frame = this.#frame;
        if (frame.list === null)
            throw new TypeError(`${operation}: the node is not in an array field`);
        assertNotTemplate(this.parent, operation);
        assertInList(frame, operation);
        return frame;
    }
}

function parentOf(state) {
    return state.depth > 1 ? state.frames[state.depth - 2].node : null;
}

// 访问一个位置上的节点，返回列表中下一项的下标。
function visit(state, node, key, list, index) {
    if (state.depth >= MAX_RECURSION) return visitDeep(state, node, key, list, index);
    const frame = push(state, node, key, list, index);
    for (;;) {
        const { enter, children, leave } = handlersOf(state, frame.node.type);
        if (enter !== null) {
            const count = run(state, frame, enter);
            if (count === REVISIT) continue;
            if (count !== UNCHANGED) return leaveAt(state, frame, count);
        }
        if (state.skipped) state.skipped = false;
        else if (children !== null && !children(frame.node, visitField, state)) return STOPPED;
        if (leave !== null) {
            const count = run(state, frame, leave);
            // 这时再跳过子节点已经没有作用，也不能影响下一个节点。
            state.skipped = false;
            if (count === REVISIT) continue;
            if (count !== UNCHANGED) return leaveAt(state, frame, count);
        }
        state.depth--;
        return frame.index + 1;
    }
}

// 访问一个字段中的全部子节点，遍历停止时返回 false。JavaScript 的树没有 TypeScript 的字段，值为 undefined。
function visitField(state, value, key) {
    if (value === null || typeof value !== "object") return true;
    if (!Array.isArray(value)) return visit(state, value, key, null, 0) !== STOPPED;
    for (let i = 0; i < value.length; ) {
        const item = value[i];
        // 数组中的空位
        if (item === null || typeof item !== "object") {
            i++;
            continue;
        }
        const next = visit(state, item, key, value, i);
        if (next === STOPPED) return false;
        // 不在 `visit` 中核对：那里再读数组，V8 遇到另一种布局（空位、元素种类）的数组时会重新编译整个 `visit`。
        i = value[next - 1] === item ? next : relocate(state, next);
    }
    return true;
}

// 刚访问的一项不在原处，访问函数通过 `ctx` 或直接修改了列表；返回下一项的下标。
function relocate(state, next) {
    const frame = state.frames[state.depth];
    if (frame.node === null) return next;
    locate(frame);
    return frame.index + 1;
}

// 两个列表轮流各取一项，就是源码顺序。
function visitTemplate(node, _visit, state) {
    const key = SUBSTITUTIONS[node.type];
    const { quasis, [key]: substitutions } = node;
    const visitPart = (list, index, key) => {
        const next = visit(state, list[index], key, list, index);
        return next === STOPPED ? STOPPED : relocate(state, next);
    };
    for (let i = 0, j = 0; i < quasis.length || j < substitutions.length; ) {
        if (i < quasis.length && (i = visitPart(quasis, i, "quasis")) === STOPPED) return false;
        if (j < substitutions.length && (j = visitPart(substitutions, j, key)) === STOPPED) return false;
    }
    return true;
}

// 同 `visit`，用显式栈代替递归。
function visitDeep(state, node, key, list, index) {
    const base = state.depth;
    let frame = push(state, node, key, list, index);
    for (;;) {
        let count;
        if (frame.keys === null) {
            frame.handlers = handlersOf(state, frame.node.type);
            count = run(state, frame, frame.handlers.enter ?? NO_HANDLERS);
            if (count === REVISIT) continue;
            if (count === UNCHANGED) {
                frame.keys = (!state.skipped && CHILD_KEYS[frame.node.type]) || NO_KEYS;
                frame.childKey = 0;
                frame.childIndex = 0;
                state.skipped = false;
                if (frame.keys === NO_KEYS || !isTemplate(frame.node)) continue;
                // 模板不会形成长链，嵌套层数受解析器的上限约束，可以递归。
                if (!visitTemplate(frame.node, visitField, state)) return STOPPED;
                frame.keys = NO_KEYS;
                continue;
            }
        } else {
            const child = pushChild(state, frame);
            if (child !== null) {
                frame = child;
                continue;
            }
            count = run(state, frame, frame.handlers.leave ?? NO_HANDLERS);
            state.skipped = false;
            if (count === REVISIT) {
                frame.keys = null;
                continue;
            }
            if (count === UNCHANGED) {
                if (frame.list !== null) locate(frame);
                count = 1;
            }
        }
        const next = leaveAt(state, frame, count);
        if (next === STOPPED || state.depth === base) return next;
        frame = state.frames[state.depth - 1];
        frame.childIndex = next;
    }
}

// 下一个子节点，没有时为 null。不在列表中的子节点访问之后，`childIndex` 是 1。
function pushChild(state, frame) {
    const { node, keys } = frame;
    for (; frame.childKey < keys.length; frame.childKey++, frame.childIndex = 0) {
        const key = keys[frame.childKey];
        const value = node[key];
        if (value === null || typeof value !== "object") continue;
        if (!Array.isArray(value)) {
            if (frame.childIndex === 0) return push(state, value, key, null, 0);
            continue;
        }
        for (; frame.childIndex < value.length; frame.childIndex++) {
            const item = value[frame.childIndex];
            if (item !== null && typeof item === "object")
                return push(state, item, key, value, frame.childIndex);
        }
    }
    return null;
}

function push(state, node, key, list, index) {
    const { frames } = state;
    let frame = frames[state.depth];
    if (frame === undefined) {
        // 后四项只有显式栈使用。
        frame = { node, key, list, index, replaced: 0, handlers: null, keys: null, childKey: 0, childIndex: 0 };
        frames.push(frame);
    } else {
        frame.node = node;
        frame.key = key;
        frame.list = list;
        frame.index = index;
        frame.replaced = 0;
        frame.keys = null;
    }
    state.depth++;
    return frame;
}

// 修改之后离开一个位置，它现在占 `count` 项；返回下一项的下标。
function leaveAt(state, frame, count) {
    if (count === STOPPED) return STOPPED;
    state.depth--;
    // 下一项已经确定，不再定位。
    frame.node = null;
    return frame.index + count;
}

// 访问函数可能直接修改了所在的列表，例如在开头加入语句。返回节点是否还在其中。
function locate(frame) {
    if (frame.list[frame.index] === frame.node) return true;
    const index = frame.list.indexOf(frame.node);
    if (index === -1) return false;
    frame.index = index;
    return true;
}

function run(state, frame, handlers) {
    for (let i = 0; i < handlers.length; i++) {
        handlers[i](frame.node, state.ctx);
        if (state.action !== NONE) return settle(state, frame);
    }
    return UNCHANGED;
}

// 执行访问函数要求的操作。
function settle(state, frame) {
    const { action, skipped, replacement } = state;
    if (action === STOP) return STOPPED;
    state.action = NONE;
    state.skipped = false;
    state.replacement = null;
    const { list, key } = frame;
    if (list !== null) assertInList(frame, action === REMOVE ? "remove" : "replace");
    if (action === REMOVE) {
        if (list === null) parentOf(state)[key] = null;
        else list.splice(frame.index, 1);
        return 0;
    }
    if (list === null) parentOf(state)[key] = replacement[0];
    else list.splice(frame.index, 1, ...replacement);
    if (++frame.replaced > MAX_REPLACEMENTS)
        throw new Error(`walk: a node was replaced ${MAX_REPLACEMENTS} times in one place`);
    frame.node = replacement[0];
    return skipped ? replacement.length : REVISIT;
}

function handlersOf(state, type) {
    return (state.handlers[type] ??= findHandlers(state.visitors, type));
}

// 进入时依次是通用、别名、按种类的访问函数，离开时次序相反；多个访问者同理。
// 每种节点只查一次，但 V8 可能把它内联进 `visit`。写成普通循环，`hooks` 的字段也总是相同，编译才不会变慢。
function findHandlers(visitors, type) {
    const enter = [];
    const leave = [];
    for (const visitor of visitors) {
        for (const hooks of visitor) {
            if (hooks.types !== null && !hooks.types.has(type)) continue;
            if (hooks.enter !== null) enter.push(hooks.enter);
            if (hooks.leave !== null) leave.unshift(hooks.leave);
        }
    }
    return {
        enter: enter.length === 0 ? null : enter,
        leave: leave.length === 0 ? null : leave,
        children: type in SUBSTITUTIONS ? visitTemplate : (CHILD_VISITORS[type] ?? null),
    };
}

// 把访问者整理成 `{ types, enter, leave }` 的列表，按进入的次序；`types` 为 null 时适用于全部节点。
function compile(visitor) {
    if (visitor === null || typeof visitor !== "object")
        throw new TypeError("walk: visitors must be an object of handlers by node type");
    const { enter, leave, ...rest } = visitor;
    for (const [name, handler] of Object.entries({ enter, leave }))
        if (handler != null && typeof handler !== "function")
            throw new TypeError(`walk: the '${name}' visitor must be a function`);
    const byAlias = [];
    const byType = [];
    for (const [name, value] of Object.entries(rest)) {
        if (value == null) continue;
        const types = aliases.get(name);
        if (types === undefined && !(name in CHILD_KEYS))
            throw new TypeError(`walk: '${name}' is not a node type or alias`);
        const hooks = typeof value === "function" ? { enter: value } : value;
        const isValid =
            typeof hooks === "object" &&
            [hooks.enter, hooks.leave].every((hook) => hook == null || typeof hook === "function");
        if (!isValid)
            throw new TypeError(`walk: the '${name}' visitor must be a function or { enter, leave }`);
        const { enter = null, leave = null } = hooks;
        (types === undefined ? byType : byAlias).push({ types: types ?? new Set([name]), enter, leave });
    }
    return [{ types: null, enter: enter ?? null, leave: leave ?? null }, ...byAlias, ...byType];
}

function assertNode(node, operation) {
    if (node === null || typeof node !== "object" || typeof node.type !== "string")
        throw new TypeError(`${operation}: expected an AST node`);
}

// 文本总比替换部分多一个，单独增删其中一项得不到合法的模板。
function assertNotTemplate(parent, operation) {
    if (isTemplate(parent))
        throw new TypeError(`${operation}: the parts of a template cannot be added or removed`);
}

function assertInList(frame, operation) {
    if (!locate(frame)) throw new TypeError(`${operation}: the node is no longer in its array`);
}
