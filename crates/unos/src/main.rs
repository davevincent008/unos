use bumpalo::Bump;
use unos_parser::parse;

fn main() -> Result<(), Box<dyn std::error::Error>> {
  let source = r#"var a = 1;var b = ++a;"#;

  let arena = Bump::new();
  let ast = parse(source, &arena)?;
  let bytes = ast.to_wire_bytes()?;

  std::fs::create_dir_all("out")?;
  std::fs::write("out/ast.bin", &bytes)?;
  std::fs::write("out/source.js", source)?;

  println!("{:#?}", ast.tree());
  println!("{} nodes, {} wire bytes", ast.node_count(), bytes.len());
  println!("Wrote out/ast.bin and out/source.js; run node js/read.mjs");

  Ok(())
}
