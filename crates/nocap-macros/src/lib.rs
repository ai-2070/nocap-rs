//! The `#[law]` attribute. It uses no parser crate, so that a crate with laws
//! depends on nothing but nocap.

use proc_macro::{Delimiter, Group, Ident, Spacing, Span, TokenStream, TokenTree};

/// Mark a function as a law: it must return `true` for every input.
///
/// The function takes named parameters, returns `bool`, and is not generic,
/// `async` or `unsafe`. It stays as it is. Under `cfg(test)` a test is added
/// that runs it on generated values, for which each parameter type has to
/// implement `nocap::Value` and `Debug`, and nocap needs its feature `std`.
///
/// `#[law(when(condition))]` states the law only for inputs that meet the
/// condition, which sees the parameters by name. Other inputs do not count as
/// cases, and a law that never got one is `untested`.
#[proc_macro_attribute]
pub fn law(args: TokenStream, item: TokenStream) -> TokenStream {
    match expand(args, item.clone()) {
        Ok(test) => item.into_iter().chain(test).collect(),
        Err((span, message)) => {
            // Keep the function, so that this is the only error.
            let error = fill("::core::compile_error! { __MESSAGE }", &|name| {
                let mut text = proc_macro::Literal::string(&message);
                text.set_span(span);
                (name == "__MESSAGE").then(|| TokenTree::from(text).into())
            });
            item.into_iter().chain(error).collect()
        }
    }
}

type Error = (Span, String);

struct Param {
    name: Ident,
    ty: TokenStream,
}

fn expand(args: TokenStream, item: TokenStream) -> Result<TokenStream, Error> {
    let when = when(args)?;
    let (name, params) = signature(item)?;

    let mut draws = TokenStream::new();
    let mut shows = TokenStream::new();
    let mut values = TokenStream::new();
    for Param { name, ty } in &params {
        let part = |hole: &str| match hole {
            "__NAME" => Some(TokenTree::from(name.clone()).into()),
            "__TYPE" => Some(ty.clone()),
            "__TEXT" => Some(text(&name.to_string())),
            _ => None,
        };
        draws.extend(fill(
            "let __NAME: __TYPE = ::nocap::Value::draw(__source);",
            &part,
        ));
        shows.extend(fill(
            r#"__values.push_str(&::std::format!("{} = {:?}\n", __TEXT, __NAME));"#,
            &part,
        ));
        values.extend(fill("__NAME,", &part));
    }
    let test = Ident::new(&format!("__nocap_law_{name}"), name.span());
    Ok(fill(
        r#"
        #[cfg(test)]
        #[test]
        fn __TEST() {
            let __place = ::nocap::run::Place {
                module: ::core::module_path!(),
                name: __TEXT,
                file: ::core::file!(),
                line: ::core::line!(),
            };
            ::nocap::run::entry(__place, |__source, __show| {
                __DRAWS
                let mut __values = ::std::string::String::new();
                if __show { __SHOWS }
                ::nocap::run::Case::of(__values, move || {
                    let __when: bool = __WHEN;
                    if !__when { return ::core::option::Option::None; }
                    ::core::option::Option::Some(__NAME(__VALUES))
                })
            });
        }
        "#,
        &|hole| match hole {
            "__TEST" => Some(TokenTree::from(test.clone()).into()),
            "__TEXT" => Some(text(&name.to_string())),
            "__NAME" => Some(TokenTree::from(name.clone()).into()),
            "__DRAWS" => Some(draws.clone()),
            "__SHOWS" => Some(shows.clone()),
            "__VALUES" => Some(values.clone()),
            "__WHEN" => Some(when.clone()),
            _ => None,
        },
    ))
}

/// The condition in `when(...)`, `true` if there is none.
fn when(args: TokenStream) -> Result<TokenStream, Error> {
    let args: Vec<TokenTree> = args.into_iter().collect();
    match args.as_slice() {
        [] => Ok(fill("true", &|_| None)),
        [TokenTree::Ident(word), TokenTree::Group(condition)]
            if word.to_string() == "when"
                && condition.delimiter() == Delimiter::Parenthesis
                && !condition.stream().is_empty() =>
        {
            Ok(condition.stream())
        }
        [first, ..] => Err((first.span(), "expected `when(condition)`".into())),
    }
}

fn signature(item: TokenStream) -> Result<(Ident, Vec<Param>), Error> {
    let mut tokens = item.into_iter();
    loop {
        match tokens.next() {
            Some(TokenTree::Ident(word)) => match word.to_string().as_str() {
                "fn" => break,
                "async" | "unsafe" => {
                    return Err((word.span(), format!("a law cannot be `{word}`")));
                }
                _ => {}
            },
            Some(_) => {}
            None => return Err((Span::call_site(), "a law is a function".into())),
        }
    }
    let Some(TokenTree::Ident(name)) = tokens.next() else {
        return Err((Span::call_site(), "a law is a function".into()));
    };
    let params = match tokens.next() {
        Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Parenthesis => {
            parameters(group.stream())?
        }
        _ => return Err((name.span(), "a law cannot be generic".into())),
    };
    let result: Vec<String> = tokens
        .take_while(|t| !matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace))
        .map(|t| t.to_string())
        .collect();
    if result != ["-", ">", "bool"] {
        return Err((name.span(), "a law returns `bool`".into()));
    }
    Ok((name, params))
}

fn parameters(list: TokenStream) -> Result<Vec<Param>, Error> {
    let mut params = Vec::new();
    let mut tokens = list.into_iter().peekable();
    while let Some(first) = tokens.next() {
        let first = match first {
            TokenTree::Ident(word) if word.to_string() == "mut" => {
                tokens.next().unwrap_or(TokenTree::Ident(word))
            }
            other => other,
        };
        let (name, colon) = (first, tokens.next());
        let (TokenTree::Ident(name), Some(TokenTree::Punct(colon))) = (&name, &colon) else {
            return Err((name.span(), "a parameter of a law is `name: Type`".into()));
        };
        if colon.as_char() != ':' || name.to_string() == "self" {
            return Err((name.span(), "a parameter of a law is `name: Type`".into()));
        }
        // The type ends at a comma that is not inside `<...>`.
        let mut ty = Vec::new();
        let (mut depth, mut arrow) = (0, false);
        for token in tokens.by_ref() {
            if let TokenTree::Punct(p) = &token {
                match p.as_char() {
                    ',' if depth == 0 => break,
                    '<' => depth += 1,
                    '>' if !arrow => depth -= 1,
                    _ => {}
                }
                arrow = p.as_char() == '-' && p.spacing() == Spacing::Joint;
            }
            ty.push(token);
        }
        params.push(Param {
            name: name.clone(),
            ty: ty.into_iter().collect(),
        });
    }
    Ok(params)
}

fn text(value: &str) -> TokenStream {
    TokenTree::from(proc_macro::Literal::string(value)).into()
}

/// Parse `template` and replace the names that `part` knows. The replacements
/// keep their own spans, so that errors in them point into the law.
fn fill(template: &str, part: &dyn Fn(&str) -> Option<TokenStream>) -> TokenStream {
    let tokens: TokenStream = template.parse().expect("the template is valid Rust");
    replace(tokens, part)
}

fn replace(tokens: TokenStream, part: &dyn Fn(&str) -> Option<TokenStream>) -> TokenStream {
    let mut out = TokenStream::new();
    for token in tokens {
        match token {
            TokenTree::Ident(word) => match part(&word.to_string()) {
                Some(stream) => out.extend(stream),
                None => out.extend([TokenTree::Ident(word)]),
            },
            TokenTree::Group(group) => {
                let mut inner = Group::new(group.delimiter(), replace(group.stream(), part));
                inner.set_span(group.span());
                out.extend([TokenTree::Group(inner)]);
            }
            other => out.extend([other]),
        }
    }
    out
}
