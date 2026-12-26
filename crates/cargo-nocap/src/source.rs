//! What the source of a crate claims and what it takes for granted, read from
//! its tokens. Code inside `verus! { .. }` is read like any other.

use std::str::FromStr;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// A place in the source.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    /// The file, relative to the package.
    pub file: String,
    /// The line, from 1.
    pub line: usize,
}

/// A function with a doc comment that starts with `THEOREM`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theorem {
    /// The end of the function's path: its file or module, its type, its name.
    pub path: String,
    /// What the comment says up to the first empty line.
    pub statement: String,
    /// Where the function is.
    pub at: At,
}

/// Something Verus takes for granted.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Assumption {
    /// What is assumed.
    pub kind: Kind,
    /// Of what.
    pub what: String,
    /// Where it says so.
    pub at: At,
}

/// The ways to take something for granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// `axiom fn`: a statement without a proof.
    Axiom,
    /// `assume_specification` and its older forms: a contract for code of others.
    Contract,
    /// `external_body`: a contract whose function is not checked against it.
    Body,
    /// The function may not return.
    Ends,
    /// `assume` or `admit`: a gap in a proof.
    Gap,
    /// A file that this module does not find by itself.
    Unread,
}

impl Kind {
    /// The kind as it is printed.
    pub fn name(self) -> &'static str {
        match self {
            Self::Axiom => "axiom",
            Self::Contract => "contract",
            Self::Body => "body",
            Self::Ends => "ends",
            Self::Gap => "gap",
            Self::Unread => "unread",
        }
    }

    /// What the reader has to believe.
    pub fn meaning(self) -> &'static str {
        match self {
            Self::Axiom => "stated without a proof",
            Self::Contract => "contracts written by hand for code that is not checked",
            Self::Body => "functions and types whose bodies are not checked",
            Self::Ends => "functions that are not shown to end",
            Self::Gap => "gaps in a proof, so nothing counts as proved",
            Self::Unread => "files that were not searched, so nothing counts as proved",
        }
    }
}

/// What was found in one file or in many.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// The theorems.
    pub theorems: Vec<Theorem>,
    /// What is assumed.
    pub assumptions: Vec<Assumption>,
    /// The module of every `proof fn canary() ensures false`, `""` for the root.
    pub canaries: Vec<String>,
}

/// Gives a file its name and its text.
pub type Load<'a> = &'a dyn Fn(&str) -> Option<(String, String)>;

/// Read a package, starting at `root` and following `mod`, `#[path]` and
/// `include!` as the compiler does, but whatever `#[cfg]` says. `load` takes
/// the path of a file from the package, with `/`, and gives the one name it has
/// however it is reached, and its text. Files in `others` that
/// are not reached so are read too: a macro may bring them in.
pub fn read(root: &str, others: &[String], load: Load<'_>) -> Result<Source, String> {
    let mut reader = Reader {
        file: String::new(),
        mod_rs: false,
        load,
        seen: Vec::new(),
        failed: None,
        source: Source::default(),
    };
    for file in std::iter::once(root).chain(others.iter().map(String::as_str)) {
        if !reader.seen.iter().any(|seen| seen == file) {
            let module = module(file);
            let scope = Scope {
                name: module.last().cloned().into_iter().collect(),
                inline: Vec::new(),
                module,
            };
            if !reader.enter(file, is_mod_rs(file), &scope) {
                return Err(format!("{file} could not be read"));
            }
        }
    }
    if let Some(error) = reader.failed {
        return Err(error);
    }
    let mut source = reader.source;
    source.assumptions.sort();
    source.assumptions.dedup();
    source.theorems.sort_by(|a, b| a.at.cmp(&b.at));
    source.theorems.dedup();
    source.canaries.sort();
    source.canaries.dedup();
    Ok(source)
}

/// The module a file is, if nothing says otherwise.
fn module(file: &str) -> Vec<String> {
    let path = file.strip_prefix("src/").unwrap_or(file);
    let path = path.strip_suffix(".rs").unwrap_or(path);
    let mut parts: Vec<String> = path
        .split('/')
        .filter(|part| *part != "..")
        .map(String::from)
        .collect();
    if matches!(
        parts.last().map(String::as_str),
        Some("mod" | "lib" | "main")
    ) {
        parts.pop();
    }
    parts
}

#[derive(Clone)]
struct Scope {
    module: Vec<String>,
    /// The end of the path of a function here.
    name: Vec<String>,
    /// The modules around it that are in the same file.
    inline: Vec<String>,
}

impl Scope {
    fn inside(&self, name: &str, is_module: bool) -> Self {
        let mut scope = self.clone();
        scope.name.push(name.to_string());
        if is_module {
            scope.module.push(name.to_string());
            scope.inline.push(name.to_string());
        }
        scope
    }
}

struct Reader<'a> {
    file: String,
    /// Its submodules are beside it, not in a directory of its name.
    mod_rs: bool,
    load: Load<'a>,
    seen: Vec<String>,
    /// The first file that is not Rust.
    failed: Option<String>,
    source: Source,
}

impl Reader<'_> {
    /// Read a file as part of `scope`. `false` if there is none.
    fn enter(&mut self, file: &str, mod_rs: bool, scope: &Scope) -> bool {
        let Some((file, text)) = (self.load)(file) else {
            return false;
        };
        // Twice in the same file is a cycle, or a module under two names.
        if self.seen.contains(&file) {
            return true;
        }
        self.seen.push(file.clone());
        let file_before = std::mem::replace(&mut self.file, file.clone());
        let mod_rs_before = std::mem::replace(&mut self.mod_rs, mod_rs);
        match TokenStream::from_str(&text) {
            Ok(tokens) => self.items(tokens, scope),
            Err(e) => {
                let line = e.span().start().line;
                self.failed.get_or_insert(format!("{file}:{line}: {e}"));
            }
        }
        self.file = file_before;
        self.mod_rs = mod_rs_before;
        true
    }

    /// `mod name;`, with the paths its attributes name.
    fn outside(&mut self, name: &str, paths: &[String], scope: &Scope, line: usize) {
        let mut inner = scope.inside(name, true);
        inner.inline.clear();
        for path in paths {
            if !self.enter(&beside(&self.file, path), true, &inner) {
                self.assume(Kind::Unread, path.clone(), line);
            }
        }
        if !paths.is_empty() {
            return;
        }
        // Below the file's own directory, or that of its module, and in the
        // directories of the inline modules around it.
        let mut dir = if self.mod_rs {
            String::new()
        } else {
            let own = self.file.rsplit('/').next().unwrap_or_default();
            format!("{}/", own.trim_end_matches(".rs"))
        };
        for outer in &scope.inline {
            dir += &format!("{outer}/");
        }
        let found = [format!("{dir}{name}.rs"), format!("{dir}{name}/mod.rs")]
            .iter()
            .any(|path| self.enter(&beside(&self.file, path), is_mod_rs(path), &inner));
        if !found {
            self.assume(Kind::Unread, format!("mod {name}"), line);
        }
    }

    /// Read a list of items, or any other tokens: what is not an item is
    /// searched for the same words.
    fn items(&mut self, tokens: TokenStream, scope: &Scope) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut docs: Vec<String> = Vec::new();
        let mut paths: Vec<String> = Vec::new();
        let mut test_only = false;
        let mut i = 0;
        while i < tokens.len() {
            let line = tokens[i].span().start().line;
            if let Some((attribute, after)) = attribute(&tokens, i) {
                match doc(&attribute) {
                    Some(text) => docs.push(text),
                    None => {
                        paths.extend(path(&attribute));
                        test_only |= attribute.to_string().replace(' ', "") == "cfg(test)";
                        self.attribute(attribute, &tokens[after..], line);
                    }
                }
                i = after;
                continue;
            }
            let word = match &tokens[i] {
                TokenTree::Ident(word) => word.to_string(),
                TokenTree::Group(group) => {
                    self.items(group.stream(), scope);
                    // Not the one of `pub(crate)`.
                    if group.delimiter() == Delimiter::Brace {
                        docs.clear();
                    }
                    i += 1;
                    continue;
                }
                token => {
                    if is(Some(token), ";") {
                        docs.clear();
                    }
                    i += 1;
                    continue;
                }
            };
            let next = tokens.get(i + 1);
            match word.as_str() {
                "fn" => {
                    if let Some(TokenTree::Ident(name)) = next {
                        self.function(&name.to_string(), &docs, &tokens, i, scope);
                        docs.clear();
                    }
                }
                "assume_specification" => {
                    let target = tokens[i..].iter().find_map(|t| match t {
                        TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => {
                            Some(text(g.stream()))
                        }
                        _ => None,
                    });
                    self.assume(Kind::Contract, target.unwrap_or_default(), line);
                }
                // Verus's are free functions. A method of that name is not one of them.
                "assume" | "admit" | "assume_new" | "assume_new_fallback"
                    if group(next, Delimiter::Parenthesis).is_some()
                        && !(i > 0
                            && (is(Some(&tokens[i - 1]), ".")
                                || word_is(&tokens[i - 1], "fn"))) =>
                {
                    self.assume(Kind::Gap, format!("{word}(..)"), line);
                }
                "include" if is(next, "!") => {
                    let path = match tokens.get(i + 2) {
                        Some(TokenTree::Group(group)) => literal(group.stream()),
                        _ => None,
                    };
                    let read = path
                        .as_ref()
                        .is_some_and(|path| self.enter(&beside(&self.file, path), true, scope));
                    if !read {
                        let what = path.unwrap_or_else(|| "include!(..)".into());
                        self.assume(Kind::Unread, what, line);
                    }
                }
                // Verus does not see the tests, and their files may be left out.
                "mod" if is(tokens.get(i + 2), ";") && test_only => {}
                "mod" if is(tokens.get(i + 2), ";") => {
                    if let Some(TokenTree::Ident(name)) = next {
                        self.outside(&name.to_string(), &paths, scope, line);
                    }
                }
                "mod" | "trait" => {
                    if let Some(TokenTree::Ident(name)) = next
                        && let Some((body, after)) = body(&tokens, i)
                    {
                        self.items(body, &scope.inside(&name.to_string(), word == "mod"));
                        docs.clear();
                        i = after;
                        continue;
                    }
                }
                "impl" => {
                    if let Some((body, after)) = body(&tokens, i)
                        && let Some(name) = self_type(&tokens[i + 1..after - 1])
                    {
                        self.items(body, &scope.inside(&name, false));
                        docs.clear();
                        i = after;
                        continue;
                    }
                }
                _ => {}
            }
            // The paths are for the next item only.
            if !matches!(word.as_str(), "pub" | "unsafe") {
                paths.clear();
                test_only = false;
            }
            i += 1;
        }
    }

    fn function(
        &mut self,
        name: &str,
        docs: &[String],
        tokens: &[TokenTree],
        i: usize,
        scope: &Scope,
    ) {
        let line = tokens[i].span().start().line;
        if i > 0 && word(&tokens[i - 1]) == "axiom" {
            self.assume(Kind::Axiom, name.to_string(), line);
        }
        let signature: Vec<String> = tokens[i + 2..]
            .iter()
            .take(4)
            .map(ToString::to_string)
            .collect();
        if name == "canary"
            && signature.len() == 4
            && signature[..3] == ["()", "ensures", "false"]
            && signature[3].starts_with('{')
        {
            self.source.canaries.push(scope.module.join("::"));
        }
        if let Some(statement) = statement(docs) {
            self.source.theorems.push(Theorem {
                path: scope.inside(name, false).name.join("::"),
                statement,
                at: self.at(line),
            });
        }
    }

    /// `rest` is what follows the attribute.
    fn attribute(&mut self, attribute: TokenStream, rest: &[TokenTree], line: usize) {
        let words = words(attribute);
        for word in words {
            let kind = match word.as_str() {
                "external_body" => Kind::Body,
                "external_type_specification"
                | "external_fn_specification"
                | "external_trait_specification"
                | "external_trait_extension" => Kind::Contract,
                "exec_allows_no_decreases_clause" | "assume_termination" => Kind::Ends,
                _ => continue,
            };
            self.assume(kind, item(rest), line);
        }
    }

    fn assume(&mut self, kind: Kind, what: String, line: usize) {
        let at = self.at(line);
        self.source.assumptions.push(Assumption { kind, what, at });
    }

    fn at(&self, line: usize) -> At {
        At {
            file: self.file.to_string(),
            line,
        }
    }
}

fn is_mod_rs(file: &str) -> bool {
    matches!(
        file.rsplit('/').next(),
        Some("mod.rs" | "lib.rs" | "main.rs")
    )
}

/// `path` taken from the directory of `file`.
fn beside(file: &str, path: &str) -> String {
    let mut parts: Vec<&str> = file.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The files of `path = ".."`, also inside `cfg_attr`.
fn path(attribute: &TokenStream) -> Vec<String> {
    let tokens: Vec<TokenTree> = attribute.clone().into_iter().collect();
    let mut found = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Group(group) => found.extend(path(&group.stream())),
            token if word(token) == "path" && is(tokens.get(i + 1), "=") => {
                found.extend(tokens.get(i + 2).and_then(|t| literal(t.clone().into())));
            }
            _ => {}
        }
    }
    found
}

/// The text of a string literal that is all there is.
fn literal(tokens: TokenStream) -> Option<String> {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    match &tokens[..] {
        [TokenTree::Literal(text)] => Some(unquote(&text.to_string())),
        _ => None,
    }
}

/// The attribute that starts at `i`, and the index after it.
fn attribute(tokens: &[TokenTree], i: usize) -> Option<(TokenStream, usize)> {
    if !is(tokens.get(i), "#") {
        return None;
    }
    let at = if is(tokens.get(i + 1), "!") {
        i + 2
    } else {
        i + 1
    };
    let attribute = group(tokens.get(at), Delimiter::Bracket)?;
    (!attribute.is_empty()).then_some((attribute, at + 1))
}

/// The text of a doc comment, which arrives as `doc = "text"`.
fn doc(attribute: &TokenStream) -> Option<String> {
    let tokens: Vec<TokenTree> = attribute.clone().into_iter().collect();
    let [name, equals, TokenTree::Literal(text)] = &tokens[..] else {
        return None;
    };
    (word(name) == "doc" && is(Some(equals), "=")).then(|| unquote(&text.to_string()))
}

/// What a theorem says, if these are the docs of one.
fn statement(docs: &[String]) -> Option<String> {
    let lines: Vec<&str> = docs
        .iter()
        .flat_map(|doc| doc.split('\n'))
        .map(str::trim)
        .skip_while(|line| !line.starts_with("THEOREM"))
        .take_while(|line| !line.is_empty())
        .collect();
    let text = lines.join(" ");
    let text = text.strip_prefix("THEOREM")?;
    Some(text.trim_start_matches(['.', ':', ' ']).to_string())
}

/// The braces of the item that starts at `i`, and the index after them.
fn body(tokens: &[TokenTree], i: usize) -> Option<(TokenStream, usize)> {
    for (at, token) in tokens.iter().enumerate().skip(i) {
        if is(Some(token), ";") {
            return None;
        }
        if let Some(body) = group(Some(token), Delimiter::Brace) {
            return Some((body, at + 1));
        }
    }
    None
}

/// The name of the type of an `impl`, given what is between the word and the
/// braces.
fn self_type(header: &[TokenTree]) -> Option<String> {
    let mut depth = 0i32;
    let mut name = None;
    let mut before = "";
    for token in header {
        match token {
            TokenTree::Punct(p) => match p.as_char() {
                '<' => depth += 1,
                // Not the end of an arrow.
                '>' if before != "-" => depth -= 1,
                _ => {}
            },
            TokenTree::Ident(word) if depth == 0 => match word.to_string().as_str() {
                "for" => name = None,
                "where" => break,
                "dyn" | "mut" | "const" => {}
                word => name = Some(word.to_string()),
            },
            _ => {}
        }
        before = if is(Some(token), "-") { "-" } else { "" };
    }
    name
}

/// The name of the item that follows an attribute.
fn item(rest: &[TokenTree]) -> String {
    let mut i = 0;
    while let Some(token) = rest.get(i) {
        if let Some((_, after)) = attribute(rest, i) {
            i = after;
            continue;
        }
        let name = || rest.get(i + 1).map(word).unwrap_or_default();
        match word(token).as_str() {
            "const" if name() == "fn" => {}
            "fn" | "struct" | "enum" | "union" | "trait" | "type" | "const" | "static" | "mod" => {
                return name();
            }
            "impl" => {
                let end = rest[i..]
                    .iter()
                    .position(|t| group(Some(t), Delimiter::Brace).is_some())
                    .map_or(rest.len(), |n| i + n);
                return format!("impl {}", self_type(&rest[i + 1..end]).unwrap_or_default());
            }
            _ => {}
        }
        i += 1;
    }
    "the whole module".into()
}

/// Every word in the tokens, at any depth.
fn words(tokens: TokenStream) -> Vec<String> {
    tokens
        .into_iter()
        .flat_map(|token| match token {
            TokenTree::Ident(word) => vec![word.to_string()],
            TokenTree::Group(group) => words(group.stream()),
            _ => Vec::new(),
        })
        .collect()
}

fn word(token: &TokenTree) -> String {
    match token {
        TokenTree::Ident(word) => word.to_string(),
        _ => String::new(),
    }
}

fn word_is(token: &TokenTree, expected: &str) -> bool {
    word(token) == expected
}

fn is(token: Option<&TokenTree>, punct: &str) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if punct.starts_with(p.as_char()))
}

fn group(token: Option<&TokenTree>, delimiter: Delimiter) -> Option<TokenStream> {
    match token {
        Some(TokenTree::Group(group)) if group.delimiter() == delimiter => Some(group.stream()),
        _ => None,
    }
}

/// Tokens as they are usually written.
fn text(tokens: TokenStream) -> String {
    let mut out = String::new();
    for token in tokens {
        let next = match &token {
            TokenTree::Group(group) => {
                let inner = text(group.stream());
                match group.delimiter() {
                    Delimiter::Parenthesis => format!("({inner})"),
                    Delimiter::Bracket => format!("[{inner}]"),
                    _ => inner,
                }
            }
            token => token.to_string(),
        };
        let wordy = |c: char| c.is_alphanumeric() || c == '_';
        if out.ends_with(',') || out.ends_with(|c| wordy(c) || c == '>') && next.starts_with(wordy)
        {
            out.push(' ');
        }
        out += &next;
    }
    out
}

fn unquote(literal: &str) -> String {
    let inner = literal
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'));
    let Some(inner) = inner else {
        // A raw string.
        return literal
            .trim_start_matches('r')
            .trim_matches('#')
            .trim_matches('"')
            .to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(c) => out.push(c),
                None => {}
            },
            (c, false) => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(file: &str, text: &str) -> Source {
        read(file, &[], &|path| {
            (path == file).then(|| (path.to_string(), text.to_string()))
        })
        .unwrap()
    }

    fn assumed(text: &str) -> Vec<(Kind, String, usize)> {
        one("src/lib.rs", text)
            .assumptions
            .into_iter()
            .map(|a| (a.kind, a.what, a.at.line))
            .collect()
    }

    #[test]
    fn theorems_are_found_with_their_path_and_statement() {
        let source = one(
            "src/part/receiver.rs",
            "verus! {
             impl<'a, F: Fn(u8) -> u8> Shape for Receiver<'a, F> where F: Copy {
                 /// Takes a part.
                 ///
                 /// THEOREM. The era of `s`
                 /// is never \"lower\".
                 ///
                 /// More.
                 #[verifier::rlimit(40)]
                 pub(crate) fn receive(&mut self) {}
                 /// Not one.
                 fn other() {}
             }
             mod inner { /** THEOREM: x */ proof fn t() {} }
             }",
        );
        let found: Vec<_> = source
            .theorems
            .iter()
            .map(|t| (t.path.as_str(), t.statement.as_str(), t.at.line))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "receiver::Receiver::receive",
                    "The era of `s` is never \"lower\".",
                    10
                ),
                ("receiver::inner::t", "x", 14),
            ]
        );
    }

    #[test]
    fn a_doc_of_something_else_is_not_a_theorem() {
        let source = one("src/lib.rs", "/// THEOREM. x\nstruct A;\nfn f() {}");
        assert_eq!(source.theorems, []);
    }

    #[test]
    fn every_kind_of_assumption_is_found() {
        assert_eq!(
            assumed(
                "verus! {
                 pub broadcast axiom fn hashes() ensures true;
                 pub assume_specification<T: Ord> [Vec::<T>::len] (v: &Vec<T>) -> (n: usize);
                 #[verifier::external_type_specification]
                 #[verifier::external_body]
                 pub struct Ex(Bytes);
                 #[verifier(external_body)] pub const fn b() {}
                 #[cfg_attr(verus_only, verifier::external_body)] impl A for B {}
                 #[verifier::exec_allows_no_decreases_clause] fn l() { loop {} }
                 fn g() { proof { if true { assume(false); } admit(); } }
                 }
                 mod m { #![verifier::external_body] }
                 include!(\"x.rs\");
                 #[path = \"../../y.rs\"] mod y;"
            ),
            [
                (Kind::Axiom, "hashes".to_string(), 2),
                (Kind::Contract, "Ex".to_string(), 4),
                (Kind::Contract, "Vec::<T>::len".to_string(), 3),
                (Kind::Body, "Ex".to_string(), 5),
                (Kind::Body, "b".to_string(), 7),
                (Kind::Body, "impl B".to_string(), 8),
                (Kind::Body, "the whole module".to_string(), 12),
                (Kind::Ends, "l".to_string(), 9),
                (Kind::Gap, "admit(..)".to_string(), 10),
                (Kind::Gap, "assume(..)".to_string(), 10),
                (Kind::Unread, "../../y.rs".to_string(), 14),
                (Kind::Unread, "x.rs".to_string(), 13),
            ]
        );
    }

    #[test]
    fn words_in_comments_and_strings_are_not_assumptions() {
        assert_eq!(
            assumed("// assume(false)\n/* admit() */ fn f() { let s = \"assume(false)\"; }"),
            []
        );
    }

    #[test]
    fn a_method_of_the_same_name_is_not_a_gap() {
        assert_eq!(
            assumed("impl W { fn admit(&mut self, n: u64) { self.w.admit(n); } }"),
            []
        );
        assert_eq!(assumed("fn f() { proof { admit(); } }").len(), 1);
    }

    #[test]
    fn a_macro_hides_nothing() {
        assert_eq!(
            assumed("macro_rules! m { () => { proof { assume(false); } } }").len(),
            1
        );
    }

    fn package(files: &[(&str, &str)], others: &[&str]) -> Source {
        let others: Vec<String> = others.iter().map(ToString::to_string).collect();
        read("src/lib.rs", &others, &|path| {
            // The package is in a directory `here`.
            let path = path.replace("../here/", "");
            let found = files.iter().find(|(file, _)| *file == path);
            found.map(|(_, text)| (path, text.to_string()))
        })
        .unwrap()
    }

    #[test]
    fn files_are_followed_and_keep_the_name_of_their_module() {
        let theorem = "/// THEOREM. x\nfn t() {}";
        let source = package(
            &[
                (
                    "src/lib.rs",
                    "#[path = \"../../other/m.rs\"] pub mod shared; mod a; mod in_ { mod b; }",
                ),
                (
                    "../other/m.rs",
                    "#[cfg(x)] include!(\"proof/inc.rs\"); mod deep;",
                ),
                (
                    "../other/proof/inc.rs",
                    "proof fn canary() ensures false {} /// THEOREM. x\nfn included() {}",
                ),
                ("../other/deep.rs", theorem),
                ("src/a.rs", "#[cfg_attr(x, path = \"c.rs\")] mod c;"),
                ("src/c.rs", theorem),
                ("src/in_/b.rs", theorem),
                ("src/by_macro.rs", theorem),
            ],
            &["src/c.rs", "src/by_macro.rs"],
        );
        assert_eq!(source.assumptions, []);
        assert_eq!(source.canaries, ["shared"]);
        let paths: Vec<_> = source.theorems.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "shared::deep::t",
                "shared::included",
                "by_macro::t",
                "a::c::t",
                "in_::b::t"
            ]
        );
    }

    #[test]
    fn a_file_reached_from_outside_is_read_once() {
        let source = package(
            &[
                ("src/lib.rs", "#[path = \"../../other/m.rs\"] mod m;"),
                ("../other/m.rs", "include!(\"../here/src/inc.rs\");"),
                ("src/inc.rs", "proof fn canary() ensures false {}"),
            ],
            &["src/inc.rs"],
        );
        assert_eq!(source.assumptions, []);
        assert_eq!(source.canaries, ["m"]);
    }

    #[test]
    fn a_file_that_is_not_there_is_an_assumption() {
        let source = package(
            &[(
                "src/lib.rs",
                "#[cfg(test)] mod t; mod a; #[path = \"b.rs\"] mod c; include!(concat!(\"x\"));",
            )],
            &[],
        );
        let what: Vec<_> = source
            .assumptions
            .iter()
            .map(|a| (a.kind, a.what.as_str()))
            .collect();
        assert_eq!(
            what,
            [
                (Kind::Unread, "b.rs"),
                (Kind::Unread, "include!(..)"),
                (Kind::Unread, "mod a")
            ]
        );
    }

    #[test]
    fn a_canary_has_to_state_false_and_nothing_else() {
        let canary = |text| one("src/a/mod.rs", text).canaries;
        assert_eq!(canary("proof fn canary() ensures false { x(); }"), ["a"]);
        assert_eq!(
            canary("mod b { proof fn canary() ensures false {} }"),
            ["a::b"]
        );
        for weak in [
            "proof fn canary() requires false ensures false {}",
            "proof fn canary(x: int) ensures false {}",
            "proof fn canary() ensures false || true {}",
            "proof fn canary() ensures true {}",
        ] {
            assert_eq!(canary(weak), [""; 0], "{weak}");
        }
    }

    #[test]
    fn paths_are_printed_as_they_are_written() {
        for path in [
            "<Bytes as Clone>::clone",
            "Entry::<'a, K, V>::or_default",
            "<[T]>::first",
        ] {
            assert_eq!(text(TokenStream::from_str(path).unwrap()), path);
        }
    }

    #[test]
    fn text_that_is_not_rust_is_an_error() {
        assert!(
            read("src/lib.rs", &[], &|_| Some((
                String::new(),
                "fn f( {".into()
            )))
            .is_err()
        );
        assert!(read("src/lib.rs", &[], &|_| None).is_err());
    }
}
