//! TypeScript plugins, made JavaScript at load time.
//!
//! The community writes MyGo plugins in both languages, and MyGo itself
//! accepts either. The sandbox only runs JavaScript, so a `.ts` entry module is
//! parsed, stripped of its types — enums and namespaces included — and printed
//! back as JavaScript before QuickJS ever sees it.

use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};
use std::path::Path;

/// `true` when `file` names a TypeScript module the sandbox can run.
pub(crate) fn is_typescript(file: &Path) -> bool {
    matches!(
        file.extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| extension.to_ascii_lowercase())
            .as_deref(),
        Some("ts" | "mts" | "cts")
    )
}

/// The JavaScript for `source`, which is answered as it is for JavaScript.
pub(crate) fn to_javascript(file: &Path, source: &str) -> Result<String, String> {
    if !is_typescript(file) {
        return Ok(source.to_string());
    }
    let allocator = Allocator::default();
    let source_type =
        SourceType::from_path(file).map_err(|reason| format!("TypeScript: {reason}"))?;
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(problem) = parsed.diagnostics.first() {
        return Err(format!("TypeScript: {problem}"));
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(&program)
        .semantic
        .into_scoping();
    let options = TransformOptions::default();
    let transformed =
        Transformer::new(&allocator, file, &options).build_with_scoping(scoping, &mut program);
    if let Some(problem) = transformed.diagnostics.first() {
        return Err(format!("TypeScript: {problem}"));
    }
    Ok(Codegen::new().build(&program).code)
}
