// 只检查类型，不运行。在 js/ 中运行：npx --package typescript@7.1.2 tsc --project test
import { CHILD_KEYS, parse, walk } from "unos";
import type { AliasMap, CallExpression, Identifier, Node, NodeType, Program, Visitors } from "unos";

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

CHILD_KEYS.Program satisfies readonly string[];
CHILD_KEYS["Identifier" satisfies NodeType];
// @ts-expect-error 只读
CHILD_KEYS.Program = [];
