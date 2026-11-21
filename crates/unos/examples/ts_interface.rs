use bumpalo::Bump;
use unos_parser::{Language, ParseError, ParseOptions, parse_with_options};

fn main() -> Result<(), ParseError> {
  let source = "interface Person { name: string }";
  let arena = Bump::new();
  let options = ParseOptions {
    language: Language::TypeScript,
    ..ParseOptions::default()
  };
  let ast = parse_with_options(source, &arena, options)?;
  println!("{source}\n{:#?}", ast.tree());
  Ok(())
}
