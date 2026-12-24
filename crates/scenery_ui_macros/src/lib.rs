//! The macros that read CSS while a program compiles.
//!
//! Use them as `scenery_ui::include_css!` and `scenery_ui::css!`, which
//! pass on the path to `scenery_ui` itself and say what they do.

use std::path::{Path, PathBuf};
use std::{env, fs, path};

use proc_macro2::{Group, Ident, Span, TokenStream, TokenTree};
use quote::{quote, quote_spanned};
use scenery_ui_style::ParsedSheet;
use syn::parse::{Parse, ParseStream};
use syn::{LitStr, Token, parse_macro_input};

/// `$crate::__private, "..."`.
struct Arguments {
    scenery_ui: TokenStream,
    literal: LitStr,
}

impl Parse for Arguments {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut scenery_ui = TokenStream::new();
        while !input.peek(Token![,]) {
            scenery_ui.extend([input.parse::<TokenTree>()?]);
        }
        input.parse::<Token![,]>()?;
        let literal = input.parse()?;
        input.parse::<Option<Token![,]>>()?;
        Ok(Self {
            scenery_ui,
            literal,
        })
    }
}

/// The classes of the stylesheet at a path, relative to this file.
#[proc_macro]
pub fn include_css(
    input: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    let arguments = parse_macro_input!(input as Arguments);
    let literal = &arguments.literal;
    let path = match resolve(literal) {
        Ok(path) => path,
        Err(message) => {
            return error(literal.span(), &message).into();
        }
    };
    let css = match fs::read_to_string(&path) {
        Ok(css) => css,
        Err(e) => {
            let message =
                format!("couldn't read `{}`: {e}", path.display());
            return error(literal.span(), &message).into();
        }
    };
    // A program may run in another folder than it was compiled in.
    let file = path::absolute(&path).ok();
    let file = file.as_deref().and_then(Path::to_str);
    let shown = path.display().to_string();
    let origin = (&*shown, 0);
    let items =
        compile(&arguments, &css, file, origin, &|line, column| {
            format!("{shown}:{line}:{column}")
        });
    quote! {
        #items
        // Compiles this again when the file changes.
        const _: &::core::primitive::str =
            ::core::include_str!(#literal);
    }
    .into()
}

/// The classes of the CSS in a string.
#[proc_macro]
pub fn css(
    input: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    let arguments = parse_macro_input!(input as Arguments);
    let span = arguments.literal.span();
    let css = arguments.literal.value();
    let file = span.unwrap().file();
    let first = span.unwrap().line();
    let before = u32::try_from(first - 1).unwrap_or_default();
    let origin = (&*file, before);
    compile(&arguments, &css, None, origin, &|line, column| {
        // Columns on the first line count from the string's own.
        match usize::try_from(line) {
            Ok(line) if line > 1 => {
                format!("{file}:{}:{column}", first + line - 1)
            }
            _ => format!("{file}:{first}"),
        }
    })
    .into()
}

/// The file `literal` names, beside the one it is written in.
fn resolve(literal: &LitStr) -> Result<PathBuf, String> {
    let written = literal.value();
    match literal.span().unwrap().local_file() {
        Some(source) => Ok(source.with_file_name(written)),
        None => search(&written),
    }
}

/// The file `written` names, where what runs this can't say which file
/// it is written in: rust-analyzer, though never the compiler. Looks
/// through the package for the Rust file that names it.
fn search(written: &str) -> Result<PathBuf, String> {
    let package = env::var_os("CARGO_MANIFEST_DIR")
        .ok_or("can't tell which package this is in")?;
    let named = format!("{written:?}");
    let mut found = Vec::new();
    let mut folders = vec![PathBuf::from(package)];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let css = folder.join(written);
        let mut names_it = false;
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                let name = path.file_name().unwrap_or_default();
                let skip = name == "target"
                    || name.as_encoded_bytes().starts_with(b".");
                if !skip {
                    folders.push(path);
                }
            } else if !names_it
                && path.extension().is_some_and(|e| e == "rs")
                && css.exists()
            {
                names_it = fs::read_to_string(&path)
                    .is_ok_and(|source| source.contains(&named));
            }
        }
        if names_it {
            found.push(css);
        }
    }
    match &found[..] {
        [_] => Ok(found.remove(0)),
        [] => Err(format!("couldn't find `{written}`")),
        [a, b, ..] => Err(format!(
            "rust-analyzer can't tell whether this is `{}` or `{}`, \
             though it compiles; another name for one helps it",
            a.display(),
            b.display()
        )),
    }
}

/// The items `css`, from `file` or written in Rust, makes, and an error for everything wrong in it, each
/// naming its `place` from its line and column.
fn compile(
    arguments: &Arguments,
    css: &str,
    file: Option<&str>,
    origin: (&str, u32),
    place: &dyn Fn(u32, u32) -> String,
) -> TokenStream {
    let span = arguments.literal.span();
    let sheet = match ParsedSheet::parse(css) {
        Ok(sheet) => sheet,
        Err(errors) => {
            return errors
                .iter()
                .map(|e| {
                    let place = place(e.line, e.column);
                    error(span, &format!("{place}: {}", e.message))
                })
                .collect();
        }
    };
    let items = match sheet.write(file, origin) {
        Ok(items) => items,
        Err(message) => return error(span, &message),
    };
    let items = items
        .parse()
        .expect("what a stylesheet is written as is Rust");
    name_crate(items, &arguments.scenery_ui)
}

fn error(span: Span, message: &str) -> TokenStream {
    quote_spanned!(span => ::core::compile_error!(#message);)
}

/// Puts `path` wherever `items` have `__scenery_ui`, as only the caller
/// knows what `scenery_ui` is called where the macro is used.
fn name_crate(items: TokenStream, path: &TokenStream) -> TokenStream {
    let is_crate = |ident: &Ident| ident == "__scenery_ui";
    items
        .into_iter()
        .flat_map(|token| match token {
            TokenTree::Ident(ident) if is_crate(&ident) => {
                path.clone()
            }
            TokenTree::Group(group) => {
                let inner = name_crate(group.stream(), path);
                TokenTree::from(Group::new(group.delimiter(), inner))
                    .into()
            }
            token => token.into(),
        })
        .collect()
}
