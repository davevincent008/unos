//! 与快照不一致、经核对不以快照为准的文件。

/// 文件不一致的理由；不在名单中时为 `None`。
pub fn reason(case: &str) -> Option<&'static str> {
  DIFFERENCES
    .iter()
    .find(|(_, files)| files.contains(&case))
    .map(|&(reason, _)| reason)
}

/// 快照缺少的字段：`(节点类型, 字段, 理由)`。快照有该字段时照常比较。
pub const MISSING_FIELDS: &[(&str, &str, &str)] = &[(
  "TSModuleDeclaration",
  "attributes",
  "名称是字符串的模块声明在 TypeScript-ESTree 中有它（convert.ts `convertModuleDeclarationAttributes`）",
)];

/// `(理由, 文件)`。
pub const DIFFERENCES: &[(&str, &[&str])] = &[
  (
    "提案 decorators 的早期错误：constructor 不能有装饰器",
    // `class Foo { @abc constructor(){} }`
    &["js/pass/1e26fc8600a9c963.js"],
  ),
  (
    "提案 decorators 的 Decorator 产生式：不带括号时只能是成员链，末尾至多一次调用",
    &[
      // `@foo()() class Baz {}`
      "js/pass/3dafa942f1e5a80e.js",
      // `@foo().bar class Baz {}`
      "js/pass/c2a2580c522164ea.js",
      // `@(foo)(bar) class Foo {}`
      "js/pass/fe6a5148e30cf688.js",
    ],
  ),
  (
    "JSX 不识别 Annex B 的 HTML 风格注释：tsc 的 scanner（tsc/internal/scanner/scanner.go）没有这种注释",
    // `<!--a`
    &["jsx/pass/2577591d02114569.jsx"],
  ),
  // 以下是 tsc 报语法类诊断、Oxc 的解析器不报的 TypeScript 文件。诊断码是 `ts_cases` 用例的基线中，或
  // 按 tsc 的源码核对的。
  (
    "严格模式的保留字不能作标识符：TS1212",
    &[
      "ts/pass/0031b7be2333b4c6.ts",
      "ts/pass/15ab849102e7e0fc.ts",
      "ts/pass/16f2b7ff37b07184.ts",
      "ts/pass/1b9dc7de33b6f8d9.ts",
      "ts/pass/28d42b43313e9bb7.ts",
      "ts/pass/304de155ef2329be.ts",
      "ts/pass/3cbe1dfc4384ab8c.ts",
      "ts/pass/451e93667e539cb0.ts",
      "ts/pass/4c58deb0719a71c6.ts",
      "ts/pass/561585a1d1b48d2c.ts",
      "ts/pass/63ff7cce08729bbf.ts",
      "ts/pass/6679bcb0abdde15d.ts",
      "ts/pass/6d843cc4c038c287.ts",
      "ts/pass/759727f4f9c05a66.ts",
      "ts/pass/7834f59bad75746a.ts",
      "ts/pass/8846b24b8619505f.ts",
      "ts/pass/906f451daf587db3.ts",
      "ts/pass/9f6c758e8ede9bd3.ts",
      "ts/pass/a10554c926a90bcf.ts",
      "ts/pass/bc1289f577537c54.ts",
      "ts/pass/c66f9b05a4765115.ts",
      "ts/pass/cbf4ea1e958949e6.ts",
      "ts/pass/d30775bc919ea070.ts",
      "ts/pass/e9894eafb3c25c4a.ts",
      "ts/pass/f35c84103668d7fd.ts",
      "ts/pass/fa9b4c03ed7570b3.ts",
    ],
  ),
  (
    "严格模式中 `eval` 与 `arguments` 不能被声明或赋值：TS1100",
    &[
      "ts/pass/02b1a63d5633246c.ts",
      "ts/pass/14beb2c3e55d7d41.ts",
      "ts/pass/1ee6b42497007497.ts",
      "ts/pass/202825efe09a4a7d.ts",
      "ts/pass/250f68ec6a80b263.ts",
      "ts/pass/37a38bc7748720d6.ts",
      "ts/pass/4d11139d66fad3a7.ts",
      "ts/pass/73c6a9ad326102c5.ts",
      "ts/pass/85d2074530615ea2.ts",
      "ts/pass/868e33630b2d0d6f.ts",
      "ts/pass/8eea5874db303af7.ts",
      "ts/pass/94e4f153b9414f42.ts",
      "ts/pass/9945a7935c057a0b.ts",
      "ts/pass/9f0f1ceb7eb2a23c.ts",
      "ts/pass/a1478aefd8c52d04.ts",
      "ts/pass/ab3a47463c674840.ts",
      "ts/pass/ae9526386193cf39.ts",
      "ts/pass/b12a20261b756226.ts",
      "ts/pass/b940c4d604067e62.ts",
      "ts/pass/c089c9099f871a03.ts",
      "ts/pass/c34725b58879bf91.ts",
      "ts/pass/c6c7eafd5697604b.ts",
      "ts/pass/cdaedf7a55f2a399.ts",
      "ts/pass/d043ff762f027873.ts",
      "ts/pass/d11ed4494fc05532.ts",
      "ts/pass/d13338c550f6da39.ts",
      "ts/pass/d1cb40379592cf36.ts",
      "ts/pass/d6ea6ffcf59b3860.ts",
      "ts/pass/d7f3b921933fd525.ts",
      "ts/pass/db5c850e6059efaf.ts",
      "ts/pass/dcdfd237a5fde28f.ts",
      "ts/pass/e11b4bf54fdd7f65.ts",
      "ts/pass/e469588d1a94f72e.ts",
      "ts/pass/e5948d5a8665e791.ts",
      "ts/pass/e66ed64171d1c499.ts",
      "ts/pass/f064e52fc9d2e938.ts",
    ],
  ),
  (
    "严格模式中不能使用 `with`：TS1101",
    &[
      "ts/pass/0a7ca55031ed225b.ts",
      "ts/pass/48cf5ad6a451757b.ts",
      "ts/pass/49bef352a1a3d874.ts",
      "ts/pass/56c6d787754b38f3.d.ts",
      "ts/pass/5760a6a745941056.ts",
      "ts/pass/64876bd1bbff4b15.ts",
      "ts/pass/7b5aea80f1955228.ts",
      "ts/pass/b406a8bde9b46310.ts",
      "ts/pass/ca25ebc1d36292df.ts",
      "ts/pass/d5bb4642c7ffd192.ts",
      "ts/pass/ee5db9dbe4b6c262.ts",
    ],
  ),
  (
    "严格模式中不能 `delete` 标识符：TS1102",
    &[
      "ts/pass/3508e4ce21d61cb7.ts",
      "ts/pass/7841c9ef6e61f5e3.ts",
      "ts/pass/7d73e48a04425ff2.ts",
      "ts/pass/99844ecead6e0cbb.ts",
      "ts/pass/dc0c5168db7f4ee9.ts",
      "ts/pass/e8ff174d5eb5ff45.ts",
      "ts/pass/f13f5742d47fa324.ts",
    ],
  ),
  (
    "标签之后不能是声明：TS1344",
    &["ts/pass/0dbf4a845318fbd5.ts", "ts/pass/53dc6bc44e432459.ts"],
  ),
  (
    "声明不能直接作语句体：TS1156",
    &["ts/pass/43c62fd095d5526a.ts", "ts/pass/b0e3ada3745059af.ts"],
  ),
  (
    "ambient 上下文中不能有语句：TS1036",
    &[
      "ts/pass/0aaf80318b149e02.d.ts",
      "ts/pass/0c5736234a02dc35.d.ts",
      "ts/pass/0d2ba8e82266fe27.d.ts",
      "ts/pass/12ede7d9925857e1.ts",
      "ts/pass/20565ccea342667a.d.ts",
      "ts/pass/421ff2d89342b152.d.ts",
      "ts/pass/44f74cd10f58da10.d.ts",
      "ts/pass/55a146e02dec82ba.d.ts",
      "ts/pass/5e75887d27529ce1.d.ts",
      "ts/pass/6edbab37bcc50b32.ts",
      "ts/pass/75bc1fcd65a9aecb.d.ts",
      "ts/pass/82d0c427cf19d4f8.d.ts",
      "ts/pass/9fb167c416ab3367.d.ts",
      "ts/pass/afad9d1e3f94e30b.d.ts",
      "ts/pass/c2b27c0235802ca7.d.ts",
      "ts/pass/de63eb7b68ad3cae.d.ts",
      "ts/pass/e9c9128e3756c2ab.d.ts",
    ],
  ),
  (
    "ambient 上下文中不能再写 `declare`：TS1038",
    &[
      "ts/pass/16e8b8d2325e69c2.d.ts",
      "ts/pass/3eba5401bd76d253.ts",
      "ts/pass/42401731ccbf0c39.ts",
      "ts/pass/5770d17182f10d97.ts",
      "ts/pass/b4421559f888dfe9.ts",
      "ts/pass/b904a99d9896c00f.ts",
      "ts/pass/ca49e0a8e9782d3a.ts",
    ],
  ),
  (
    "声明文件的顶层声明须带 `declare` 或 `export`：TS1046",
    &[
      "ts/pass/508fcb82092c6e8f.d.ts",
      "ts/pass/75b6b4bbeefc890c.d.ts",
      "ts/pass/7b164c3ee6071375.d.ts",
      "ts/pass/7bf05cecb2d26603.d.ts",
    ],
  ),
  (
    "ambient 上下文中不能有生成器与 `async`：TS1221、TS1040",
    &[
      "ts/pass/261dcc0492a4ce51.ts",
      "ts/pass/388c8688032f3ad5.d.ts",
      "ts/pass/6fbe5a05731c9f69.ts",
      "ts/pass/bd2ce51254e05eef.d.ts",
      "ts/pass/d5c9f9558392a955.ts",
    ],
  ),
  (
    "重载签名不能是生成器：TS1222",
    &["ts/pass/34d7bbe73d3532bc.ts", "ts/pass/50a85f4eeff0066d.ts"],
  ),
  (
    "修饰符的位置、顺序或组合不合法：TS1079、TS1243、TS1244、TS1253、TS18019",
    &[
      "ts/pass/3a020688766ba4a8.ts",
      "ts/pass/6eaac61625385e7c.ts",
      "ts/pass/7158dfb3b9420822.ts",
      "ts/pass/77c6fc7bc013a992.ts",
      "ts/pass/82d7cf2791a38fb6.ts",
      "ts/pass/93c8b6892fa0ecb5.ts",
      "ts/pass/95cfa8bb710f9975.ts",
      "ts/pass/a074847de3073f52.ts",
      "ts/pass/c2c9195d163c0a6b.ts",
    ],
  ),
  (
    "import 声明不能带可访问性修饰符与 `static`：TS1044",
    &["ts/pass/1df12ad4e3b8d7d3.module.ts"],
  ),
  (
    "这里不能有装饰器：TS1206",
    &["ts/pass/862931086c75a97a.ts", "ts/pass/acadfa1617f69c62.ts"],
  ),
  (
    "对象字面量中有同名成员：TS1117、TS1118、TS2300",
    &[
      "ts/pass/0ac8de8b74a5496e.ts",
      "ts/pass/3ebc3ff32e8e114e.ts",
      "ts/pass/41342b042bf3c830.ts",
      "ts/pass/5f474def15afc0ba.module.ts",
      "ts/pass/6435e0ac3f4d3dfe.ts",
      "ts/pass/7a8449abb30fc454.ts",
      "ts/pass/82fcab40451e3ee8.ts",
      "ts/pass/94d2bec4cada0314.ts",
      "ts/pass/a96dbca1185b63ff.ts",
      "ts/pass/befcd8c0ed48a64a.ts",
      "ts/pass/bf0548834637294a.ts",
      "ts/pass/cbb72b83a2d3e667.ts",
      "ts/pass/e31a70fb6cb7653b.ts",
      "ts/pass/eaf144dc3064b9b7.ts",
    ],
  ),
  (
    "class 字段的计算属性名须是字面量或名称：TS1166",
    &[
      "ts/pass/17630f0bd62cca12.module.ts",
      "ts/pass/302f5a5d1adde2ec.ts",
      "ts/pass/31ce58723734d3a6.ts",
      "ts/pass/4a98fe24e559f004.module.ts",
      "ts/pass/4d7a19b7fdccf1ed.ts",
      "ts/pass/4fe780357fe34e43.ts",
      "ts/pass/761d89e606d60666.ts",
      "ts/pass/76f97e58c72dd27a.ts",
      "ts/pass/92bf9839e41e9788.ts",
      "ts/pass/a7b4431348cc2437.ts",
      "ts/pass/c2d7a1f8656f868b.ts",
    ],
  ),
  (
    "接口与对象类型的计算属性名须是字面量或名称：TS1169、TS1170",
    &[
      "ts/pass/0ca878b94fad0c9e.ts",
      "ts/pass/18c3d868b4b4ba5c.ts",
      "ts/pass/6508c4263b7fe462.ts",
      "ts/pass/701a11fdbae7b232.ts",
      "ts/pass/84991c3eb5d0b098.ts",
      "ts/pass/a6b3aea2a038d0da.ts",
      "ts/pass/e16c807a2f8fd885.ts",
      "ts/pass/fb8e77dac7d86a18.ts",
    ],
  ),
  (
    "访问器不能有类型参数，setter 不能有返回类型与可选参数：TS1094、TS1095、TS1051",
    &[
      "ts/pass/079c4c7969f49f63.ts",
      "ts/pass/503197694aa4ef48.ts",
      "ts/pass/919217c3d685bce0.ts",
      "ts/pass/c438dc5ce5af8819.ts",
      "ts/pass/c52d03820b04184f.ts",
    ],
  ),
  (
    "构造函数不能有这个修饰符：TS1089",
    &["ts/pass/b6c035f4dbcc7229.ts"],
  ),
  (
    "class 静态块中不能使用 `await`：TS18038、TS18054",
    &["ts/pass/90486d84e68ea9b2.ts", "ts/pass/f6b25ca3f396b62c.ts"],
  ),
  (
    "不能给私有方法赋值：TS2803",
    &[
      "ts/pass/3dce0b658e32e526.ts",
      "ts/pass/56976e069ac28e44.ts",
      "ts/pass/a6b80ef9d890d336.ts",
    ],
  ),
  (
    "类型断言不加括号时不是 LeftHandSideExpression，不能作赋值目标（parser.go \
     `parseAssignmentExpressionOrHigherWorker`）：TS1005",
    &["ts/pass/65b801024ddbf3ae.ts", "ts/pass/93f72d3cbdeda46c.ts"],
  ),
  (
    "for-in 与 for-of 的变量不能有类型注解：TS2404、TS2483",
    &[
      "ts/pass/318c047149c07e0a.ts",
      "ts/pass/38d33f7d57368c82.ts",
      "ts/pass/3fadbeb91ac10ea4.ts",
      "ts/pass/ea047b1176328046.ts",
      "ts/pass/f1f6a82fe0478b2b.ts",
      "ts/pass/f33ad8d354c3b251.ts",
    ],
  ),
  (
    "catch 参数的类型注解只能是 `any` 或 `unknown`：TS1196",
    &["ts/pass/c37db8404cdf4f4b.ts"],
  ),
  (
    "必选参数不能在可选参数之后：TS1016",
    &["ts/pass/8ef7b9de354f74a0.ts"],
  ),
  (
    "索引签名的参数类型：TS1268、TS1337",
    &["ts/pass/b9c23422d04ecc14.ts"],
  ),
  (
    "类型参数的 `const` 只能用于函数、方法与 class：TS1277",
    &["ts/pass/d332f4699a532389.ts"],
  ),
  (
    "`infer` 只能在条件类型的 `extends` 子句中：TS1338",
    &[
      "ts/pass/848d66024bb3381a.ts",
      "ts/pass/a578a02b10654578.module.ts",
    ],
  ),
  (
    "条件类型的 `extends` 子句中，参数的类型不能是不加括号的条件类型（parser.go `parseType`）：TS1005",
    &["ts/pass/7abadbdb73780802.ts"],
  ),
  (
    "`unique` 之后须是 `symbol`，且只能用于 const 变量与只读属性：TS1005、TS1332",
    &["ts/pass/2deb3a71d592373d.ts", "ts/pass/d0caa78c14e42add.ts"],
  ),
  (
    "JSDoc 类型只能写在注释中：TS17019、TS17020、TS1110",
    &[
      "ts/pass/6fed8da86bcd6672.ts",
      "ts/pass/804f660ade28d348.ts",
      "ts/pass/d8928c4e1ac58f4a.ts",
    ],
  ),
  (
    "namespace 中不能有默认导出：TS1319",
    &["ts/pass/005771721ded53cc.ts", "ts/pass/48f979aa1e15c91f.ts"],
  ),
  (
    "ambient 模块与模块增强不能带 `export`：TS2668",
    &[
      "ts/pass/64a28c8f2a35211f.ts",
      "ts/pass/93fb16865e3bdeb3.module.ts",
      "ts/pass/a8342e8b030ae04c.ts",
    ],
  ),
  (
    "名称是字符串的模块声明须是 ambient：TS1035",
    &["ts/pass/5e1b8c66a5a8983f.ts", "ts/pass/94058e6d9019c4ee.ts"],
  ),
  (
    "ambient 模块的名称至多一个 `*`：TS5061",
    &["ts/pass/a14ad5cfabdb2954.ts"],
  ),
  (
    "namespace 只能在文件、namespace 或模块的顶层：TS1235",
    &["ts/pass/b8be7e1ace965182.ts"],
  ),
  (
    "`export as namespace` 只能在声明文件中：TS1315",
    &["ts/pass/7ebaf305e696e173.ts", "ts/pass/9953f6911dd63871.ts"],
  ),
  (
    "U+0085 不是空白（ES2026 §12.2 WhiteSpace）：TS1127",
    &["ts/pass/2e209f22110fff1d.ts", "ts/pass/e621811aad2a4009.ts"],
  ),
  (
    "没有 `u`、`v` 标志的正则中不能用 `\\u{…}`：TS1538",
    &["ts/pass/30eabe9a0e8e1fbf.ts"],
  ),
  (
    "JSX 标签名之后的 `<<` 不拆成两个 `<`（parser.go `parseTypeArguments`）",
    &["ts/pass/fe6dd15e338803c5.tsx"],
  ),
  (
    "unos 的缺陷：ambient 上下文中剩余参数之后可以有尾逗号，tsc 的 `checkGrammarParameterList` \
     （tsc/internal/checker/grammarchecks.go）在此不检查，unos 误报 TS1013",
    &["ts/pass/1314f72c6fbfb2d0.ts"],
  ),
];
