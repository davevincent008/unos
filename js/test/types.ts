// 只检查类型，不运行。在 js/ 中运行：npx --package typescript@7.1.2 tsc --project test
import { b, CHILD_KEYS, parse, TokenKind, walk } from "unos";
import type {
    AliasMap,
    CallExpression,
    Identifier,
    Node,
    NodeFields,
    NodeType,
    Program,
    TokenKindMap,
    TokenList,
    Visitors,
} from "unos";

const { program } = parse("a;");
program satisfies Program;
program.sourceType satisfies "script" | "module";

// 值字段是精确的，子节点判断 `type` 之后收窄
walk(program, {
    enter(node, ctx) {
        node satisfies Node;
        ctx.parent satisfies Node | null;
        ctx.key satisfies string | null;
        ctx.index satisfies number | null;
        ctx.ancestors() satisfies Node[];
    },
    CallExpression: {
        enter(node, ctx) {
            node satisfies CallExpression;
            if (node.callee.type === "Identifier") node.callee.name satisfies string;
            // @ts-expect-error 没有判断种类
            node.callee.name;
            ctx.replace([...node.arguments]);
        },
        leave: (node) => void node.optional,
    },
    BinaryExpression(node) {
        node.operator satisfies string;
        // @ts-expect-error `&&` 属于 LogicalExpression
        node.operator === "&&";
    },
    Literal(node) {
        node.value satisfies string | number | bigint | boolean | RegExp | null;
        node.regex?.flags satisfies string | undefined;
    },
    ArrayExpression(node) {
        node.elements[0]?.type satisfies NodeType | undefined;
        // @ts-expect-error 可以有空位
        node.elements[0].type;
    },
    Function(node) {
        node satisfies AliasMap["Function"];
        node.params satisfies Node[];
        if (node.type === "ArrowFunctionExpression") node.id satisfies null;
    },
    // 只在 TypeScript 中输出的字段是可选的，`TS` 开头的节点总有全部字段
    Identifier: (node) => void (node.typeAnnotation satisfies Node | null | undefined),
    TSTypeReference: (node) => void (node.typeArguments satisfies Node | null),
});

// @ts-expect-error 不是节点种类或别名
walk(program, { Identifer() {} });
// @ts-expect-error `enter` 须是函数
walk(program, { Identifier: { enter: 1 } });
walk(program, [{ Class() {} }, {}]);

const identifier: Identifier = { type: "Identifier", start: 0, end: 0, name: "a" };
const visitors: Visitors = {
    Identifier(_, ctx) {
        ctx.replace(identifier);
        ctx.insertAfter(identifier);
        // @ts-expect-error 缺少位置与名称
        ctx.replace({ type: "Identifier" });
    },
};
walk(identifier, visitors);

// 可以省略的字段有默认值，返回具体的节点类型
b.CallExpression({ callee: b.Identifier({ name: "f" }) }) satisfies CallExpression;
b.Identifier({ name: "a", start: 1, end: 2, optional: true }).name satisfies string;
b.Literal({ value: 1 }).raw satisfies string;
b.ThisExpression();
b.ArrayExpression().elements.push(null);
b.MemberExpression({ object: b.Super(), property: identifier, computed: false });
b.TSInstantiationExpression({ expression: identifier, typeArguments: b.TSTypeParameterInstantiation() });
// @ts-expect-error `computed` 区分两种成员访问，没有默认值
b.MemberExpression({ object: b.Super(), property: identifier });
// @ts-expect-error 函数必须有体
b.FunctionDeclaration({ id: identifier });
// @ts-expect-error 缺少 `value`
b.Literal({});
// @ts-expect-error 有必填字段时不能省略参数
b.Identifier();
// @ts-expect-error 字段名拼错
b.CallExpression({ callee: identifier, argument: [] });
// @ts-expect-error 没有这个运算符
b.UnaryExpression({ operator: "#", argument: identifier });
// @ts-expect-error 不是节点种类
b.Identifer;

// 可以由旧节点得出，种类以调用的函数为准
const wrap = (node: CallExpression) => b.NewExpression({ ...node });
wrap(b.CallExpression({ callee: identifier })).type satisfies "NewExpression";
const named = (fields: NodeFields<"Identifier">) => b.Identifier(fields);
named({ name: "a" });

CHILD_KEYS.Program satisfies readonly string[];
CHILD_KEYS["Identifier" satisfies NodeType];
// @ts-expect-error 只读
CHILD_KEYS.Program = [];

const { tokens } = parse("a => b;", { tokens: true });
tokens satisfies TokenList;
tokens.kind(0) satisfies TokenKind;
tokens.range(program) satisfies [number, number];
const arrow: TokenKindMap["Arrow"] = TokenKind.Arrow;
if (tokens.kind(1) === arrow) tokens.text(1) satisfies string;
// @ts-expect-error 没有这个种类
TokenKind.Arow;
// @ts-expect-error 种类不是名称
tokens.kind(1) === "Arrow";
// @ts-expect-error 只读
tokens.length = 0;
// @ts-expect-error 须是布尔值
parse("a", { tokens: 1 });
