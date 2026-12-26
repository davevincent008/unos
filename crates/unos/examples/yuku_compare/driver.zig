//! `yuku_compare` 示例调用 Yuku 的入口，由它写到 Yuku 检出的 `profile/native.zig` 后用
//! `zig build profile` 构建。只跑到指定终点并输出内存与耗时，其余逻辑都在 Rust 中。
//!
//! 参数：`<终点> <语言> <source type> <预热次数> <采样次数> <文件>`
//! 输出：`<字节数>\t<耗时中位数（纳秒）>`；字节数是 arena 的容量，`encode` 是输出的长度。
//! `encode` 只测编码，并把结果写到 `<文件>.yuku`，供 `driver.mjs` 读取。

const std = @import("std");
const parser = @import("parser");
const transfer = @import("transfer");

const Endpoint = enum { ast, check, model, @"check-model", encode };
const Tree = parser.ast.Tree;
const Error = std.mem.Allocator.Error;

pub fn main(init: std.process.Init) !void {
    const gpa = std.heap.c_allocator;
    const io = init.io;
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    if (args.len != 7) return error.InvalidArguments;
    const endpoint = std.meta.stringToEnum(Endpoint, args[1]) orelse return error.InvalidEndpoint;
    // 与 unos 对齐：保留括号节点，不收集注释与 token。
    const options: parser.Options = .{
        .lang = std.meta.stringToEnum(parser.ast.Lang, args[2]) orelse return error.InvalidLang,
        .source_type = std.meta.stringToEnum(parser.ast.SourceType, args[3]) orelse
            return error.InvalidSourceType,
        .preserve_parens = true,
        .comments = .none,
        .tokens = false,
    };
    const warmups = try std.fmt.parseInt(usize, args[4], 10);
    const samples = try gpa.alloc(i96, try std.fmt.parseInt(usize, args[5], 10));
    const source = try std.Io.Dir.cwd().readFileAlloc(io, args[6], gpa, .limited(64 * 1024 * 1024));

    var bytes: usize = 0;
    for (0..warmups + samples.len) |i| {
        var tree: Tree = undefined;
        var encoded: []align(4) u8 = &.{};
        if (endpoint == .encode) tree = try parser.parse(gpa, source, options);
        const start = std.Io.Timestamp.now(io, .awake);
        switch (endpoint) {
            .ast => try gateAst(&tree, source, options),
            .check => try gateCheck(&tree, source, options),
            .model => try gateModel(&tree, source, options),
            .@"check-model" => try gateCheckModel(&tree, source, options),
            .encode => encoded = try gateEncode(&tree),
        }
        const elapsed = start.untilNow(io, .awake).toNanoseconds();
        if (i >= warmups) samples[i - warmups] = elapsed;

        if (tree.diagnostics.items.len > 0) {
            const first = tree.diagnostics.items[0];
            std.debug.print("byte {d}: {s}\n", .{ first.span.start, first.message });
            return error.UnexpectedDiagnostic;
        }
        // 语法树与模型都在这个 arena 中。
        bytes = if (endpoint == .encode) encoded.len else tree.arena.queryCapacity();
        if (endpoint == .encode and i == 0) {
            const path = try std.fmt.allocPrint(gpa, "{s}.yuku", .{args[6]});
            try std.Io.Dir.cwd().writeFile(io, .{ .sub_path = path, .data = encoded });
        }
        gpa.free(encoded);
        tree.deinit();
    }

    std.mem.sort(i96, samples, {}, std.sort.asc(i96));
    var buffer: [64]u8 = undefined;
    const line = try std.fmt.bufPrint(&buffer, "{d}\t{d}\n", .{ bytes, samples[samples.len / 2] });
    try std.Io.File.stdout().writeStreamingAll(io, line);
}

// 每个终点一个不内联的函数，供 Callgrind 按函数名（`native.gate…`）单独采集。

noinline fn gateAst(tree: *Tree, source: []const u8, options: parser.Options) Error!void {
    tree.* = try parser.parse(std.heap.c_allocator, source, options);
}

noinline fn gateCheck(tree: *Tree, source: []const u8, options: parser.Options) Error!void {
    tree.* = try parser.parse(std.heap.c_allocator, source, options);
    try parser.semantic.check(tree);
}

noinline fn gateModel(tree: *Tree, source: []const u8, options: parser.Options) Error!void {
    tree.* = try parser.parse(std.heap.c_allocator, source, options);
    const model = try parser.semantic.analyze(tree, .{ .check = false });
    std.mem.doNotOptimizeAway(&model);
}

noinline fn gateCheckModel(tree: *Tree, source: []const u8, options: parser.Options) Error!void {
    tree.* = try parser.parse(std.heap.c_allocator, source, options);
    const model = try parser.semantic.analyze(tree, .{ .check = true });
    std.mem.doNotOptimizeAway(&model);
}

/// 源码字节偏移到 UTF-16 的换算表也在这里建立：Yuku 的编码结果中已是 UTF-16 偏移。
noinline fn gateEncode(tree: *const Tree) Error![]align(4) u8 {
    const gpa = std.heap.c_allocator;
    var offsets: transfer.utf16.Offsets = try .init(gpa, tree.source);
    defer offsets.deinit(gpa);
    const sections: transfer.Sections = .{ .nodes = true };
    const out = try gpa.alignedAlloc(u8, .of(u32), transfer.bufferSize(tree, sections));
    _ = transfer.serializeInto(tree, &offsets, out, sections);
    return out;
}
