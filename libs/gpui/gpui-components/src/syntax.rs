//! Syntax colors for a code viewer, by a small hand tokenizer over a file's code types (Rust, Python,
//! JavaScript, TypeScript, Swift, Go, C, C++, Java, Ruby, shell, TOML, YAML, HTML, XML, CSS, SQL, Lua, shaders, Nix
//! and JSON): keywords, strings, comments, numbers and type names, each an ink from the theme's tokens.
//!
//! **Why not tree-sitter.** gpui-component's highlighter needs its `tree-sitter` feature and a grammar crate per
//! language. Measured: the 18 grammars it
//! pins for these types add 18.8 MB to a release binary (17.3 MB of parse tables), against a few kilobytes here;
//! shaders and Nix have no grammar there at all. A viewer that draws at most 400 lines needs its words colored, not a
//! parse tree.
//!
//! The tokenizer reads the drawn text once (linear, no backtracking); a host caches its runs with the text's cut. It
//! never fails: a type it does not know draws in one ink, as before.
//!
//! It lives in the kit so a host's file panes (on the Mac and on a phone) color code with the same tokenizer and
//! inks instead of a copy.

use std::ops::Range;

use gpui::{HighlightStyle, Hsla, Rgba};

use crate::theme::{contrast, hex, mix, Theme};

/// What a run of code is, for its ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CodeInk {
    Plain,
    Keyword,
    /// A string or character literal.
    Text,
    Comment,
    Number,
    /// A type's name (a built-in type, or a capitalized name where the language capitalizes types), an HTML tag.
    Kind,
}

/// A byte range of the text and its ink.
pub type CodeRun = (Range<usize>, CodeInk);

/// How one language writes comments, strings and words.
struct Lang {
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    /// String delimiters, longest first (`"""` before `"`); one in `raw` has no escapes.
    quotes: &'static [&'static str],
    raw: &'static [&'static str],
    /// Words, space-separated.
    keywords: &'static str,
    kinds: &'static str,
    /// A capitalized name is a type (Rust, Swift, Java, TypeScript...).
    capital_kinds: bool,
    /// Keywords match in any case (SQL).
    any_case: bool,
    /// `<tag` and `</tag` are kinds (HTML, XML).
    tags: bool,
    /// `'` opens a string only when it closes within a character (Rust's lifetimes stay plain).
    short_quote: bool,
    /// A word may hold `-` (CSS's properties).
    dashes: bool,
    /// `$#` and `${#` are not comments (shell).
    shell: bool,
}

const C_KINDS: &str = "void char short int long float double signed unsigned bool size_t int8_t \
    int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t";
const C_WORDS: &str = "auto break case const continue default do else enum extern for goto if \
    inline register return sizeof static struct switch typedef union volatile while true false \
    NULL #include #define #if #ifdef #ifndef #endif #else #pragma";
const CPP_WORDS: &str = "auto break case catch class const constexpr continue default delete do \
    else enum explicit extern for friend if inline namespace new noexcept nullptr operator \
    override private protected public return sizeof static struct switch template this throw try \
    typedef typename union using virtual volatile while true false #include #define #if #ifdef \
    #ifndef #endif #else #pragma";
const RUST_WORDS: &str = "as async await break const continue crate dyn else enum extern false fn \
    for if impl in let loop match mod move mut pub ref return self Self static struct super trait \
    true type unsafe use where while";
const RUST_KINDS: &str =
    "i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str";
const PY_WORDS: &str = "and as assert async await break class continue def del elif else except \
    False finally for from global if import in is lambda None nonlocal not or pass raise return \
    self True try while with yield";
const PY_KINDS: &str = "int float str bool bytes list dict set tuple object";
const JS_WORDS: &str = "async await break case catch class const continue debugger default \
    delete do else export extends false finally for from function if import in instanceof let new \
    null of return static super switch this throw true try typeof undefined var void while with \
    yield";
const TS_WORDS: &str = "abstract as async await break case catch class const continue declare \
    default delete do else enum export extends false finally for from function if implements \
    import in instanceof interface keyof let namespace new null of private protected public \
    readonly return static super switch this throw true try type typeof undefined var void while \
    yield";
const TS_KINDS: &str = "string number boolean any unknown never object bigint symbol";
const SWIFT_WORDS: &str = "actor as associatedtype async await break case catch class continue \
    default defer deinit do else enum extension fallthrough false fileprivate for func guard if \
    import in init inout internal is let nil open operator private protocol public repeat return \
    self Self static struct subscript super switch throw throws true try typealias var where while";
const GO_WORDS: &str = "break case chan const continue default defer else fallthrough false for \
    func go goto if import interface iota map nil package range return select struct switch true \
    type var";
const GO_KINDS: &str = "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 \
    int64 rune string uint uint8 uint16 uint32 uint64 uintptr any";
const JAVA_WORDS: &str = "abstract assert break case catch class const continue default do else \
    enum extends final finally for if implements import instanceof interface native new null \
    package private protected public record return static super switch synchronized this throw \
    throws try var void volatile while true false";
const JAVA_KINDS: &str = "boolean byte char short int long float double";
const RUBY_WORDS: &str = "alias and begin break case class def defined? do else elsif end ensure \
    false for if in module next nil not or redo require rescue retry return self super then true \
    undef unless until when while yield";
const SH_WORDS: &str = "if then else elif fi case esac for while until do done in function return \
    local export readonly set unset shift exit echo source true false";
const LITERALS: &str = "true false null";
const YAML_WORDS: &str = "true false null yes no on off";
const SQL_WORDS: &str = "select from where and or not insert into values update set delete create \
    table drop alter add index on join left right inner outer group by order having limit offset \
    as distinct union all null is in like between case when then else end primary key foreign \
    references default with returning exists";
const SQL_KINDS: &str =
    "integer int bigint smallint text varchar char boolean real double numeric \
    date timestamp blob json";
const LUA_WORDS: &str = "and break do else elseif end false for function goto if in local nil not \
    or repeat return then true until while";
const SHADER_WORDS: &str = "if else for while do return break continue discard struct const \
    uniform in out inout layout fn let var kernel vertex fragment using namespace constant device \
    thread threadgroup #include #define #version true false";
const SHADER_KINDS: &str = "void bool int uint float half double vec2 vec3 vec4 mat2 mat3 mat4 \
    ivec2 ivec3 ivec4 float2 float3 float4 half2 half3 half4 float4x4 float3x3 sampler2D texture2d \
    f32 i32 u32 vec2f vec3f vec4f";
const NIX_WORDS: &str = "let in with rec inherit if then else assert import true false null or";
const CSS_WORDS: &str = "@media @import @keyframes @font-face @supports !important";

const SLASHES: &[&str] = &["//"];
const HASH: &[&str] = &["#"];
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const NONE: &[&str] = &[];

const fn lang(
    line: &'static [&'static str],
    block: &'static [(&'static str, &'static str)],
    quotes: &'static [&'static str],
    keywords: &'static str,
    kinds: &'static str,
) -> Lang {
    Lang {
        line,
        block,
        quotes,
        raw: NONE,
        keywords,
        kinds,
        capital_kinds: false,
        any_case: false,
        tags: false,
        short_quote: false,
        dashes: false,
        shell: false,
    }
}

static RUST: Lang = Lang {
    capital_kinds: true,
    short_quote: true,
    ..lang(SLASHES, C_BLOCK, &["\"", "'"], RUST_WORDS, RUST_KINDS)
};
static PYTHON: Lang = Lang {
    capital_kinds: true,
    ..lang(HASH, &[], &["\"\"\"", "'''", "\"", "'"], PY_WORDS, PY_KINDS)
};
static JS: Lang = Lang {
    capital_kinds: true,
    ..lang(SLASHES, C_BLOCK, &["\"", "'", "`"], JS_WORDS, "")
};
static TS: Lang = Lang {
    capital_kinds: true,
    ..lang(SLASHES, C_BLOCK, &["\"", "'", "`"], TS_WORDS, TS_KINDS)
};
static SWIFT: Lang = Lang {
    capital_kinds: true,
    ..lang(SLASHES, C_BLOCK, &["\"\"\"", "\""], SWIFT_WORDS, "")
};
static GO: Lang = Lang {
    raw: &["`"],
    ..lang(SLASHES, C_BLOCK, &["\"", "'", "`"], GO_WORDS, GO_KINDS)
};
static C: Lang = lang(SLASHES, C_BLOCK, &["\"", "'"], C_WORDS, C_KINDS);
static CPP: Lang = Lang {
    capital_kinds: true,
    ..lang(SLASHES, C_BLOCK, &["\"", "'"], CPP_WORDS, C_KINDS)
};
static JAVA: Lang = Lang {
    capital_kinds: true,
    ..lang(
        SLASHES,
        C_BLOCK,
        &["\"\"\"", "\"", "'"],
        JAVA_WORDS,
        JAVA_KINDS,
    )
};
static RUBY: Lang = Lang {
    capital_kinds: true,
    ..lang(HASH, &[], &["\"", "'"], RUBY_WORDS, "")
};
static SHELL: Lang = Lang {
    raw: &["'"],
    shell: true,
    ..lang(HASH, &[], &["\"", "'"], SH_WORDS, "")
};
static TOML: Lang = Lang {
    raw: &["'''", "'"],
    ..lang(HASH, &[], &["\"\"\"", "'''", "\"", "'"], LITERALS, "")
};
static YAML: Lang = Lang {
    raw: &["'"],
    ..lang(HASH, &[], &["\"", "'"], YAML_WORDS, "")
};
static JSON: Lang = lang(NONE, &[], &["\""], LITERALS, "");
static MARKUP: Lang = Lang {
    tags: true,
    raw: &["\"", "'"],
    ..lang(NONE, &[("<!--", "-->")], &["\"", "'"], "", "")
};
static CSS: Lang = Lang {
    dashes: true,
    ..lang(NONE, C_BLOCK, &["\"", "'"], CSS_WORDS, "")
};
static SQL: Lang = Lang {
    any_case: true,
    raw: &["'"],
    ..lang(&["--"], C_BLOCK, &["'", "\""], SQL_WORDS, SQL_KINDS)
};
static LUA: Lang = lang(&["--"], &[("--[[", "]]")], &["\"", "'"], LUA_WORDS, "");
static SHADER: Lang = Lang {
    capital_kinds: true,
    ..lang(SLASHES, C_BLOCK, &["\""], SHADER_WORDS, SHADER_KINDS)
};
static NIX: Lang = Lang {
    raw: &["''"],
    ..lang(HASH, C_BLOCK, &["''", "\""], NIX_WORDS, "")
};

/// The language a code type is written in (`None`: one ink).
fn lang_for(mime: &str) -> Option<&'static Lang> {
    Some(match mime {
        "text/x-rust" => &RUST,
        "text/x-python" => &PYTHON,
        "text/javascript" | "application/javascript" => &JS,
        "text/x-typescript" => &TS,
        "text/x-swift" => &SWIFT,
        "text/x-go" => &GO,
        "text/x-c" => &C,
        "text/x-c++" => &CPP,
        "text/x-java" => &JAVA,
        "text/x-ruby" => &RUBY,
        "text/x-shellscript" | "application/x-sh" => &SHELL,
        "text/x-toml" | "application/toml" => &TOML,
        "text/x-yaml" | "application/yaml" => &YAML,
        "application/json" => &JSON,
        "text/html" | "text/xml" | "application/xml" => &MARKUP,
        "text/css" => &CSS,
        "text/x-sql" => &SQL,
        "text/x-lua" => &LUA,
        "text/x-shader" => &SHADER,
        "text/x-nix" => &NIX,
        _ => return None,
    })
}

/// The code type a fenced block's language names (```` ```rust ````, ```` ```py ````, ```` ```sh ````;
/// the word the cut keeps, lowercased), as file.v1's sniff names that type; `None` for a language the tokenizer does
/// not know and for a bare fence.
pub fn fence_mime(info: &str) -> Option<&'static str> {
    Some(match info {
        "rust" | "rs" => "text/x-rust",
        "python" | "py" | "python3" => "text/x-python",
        "javascript" | "js" | "jsx" | "mjs" | "cjs" | "node" => "text/javascript",
        "typescript" | "ts" | "tsx" => "text/x-typescript",
        "swift" => "text/x-swift",
        "go" | "golang" => "text/x-go",
        "c" | "h" | "objc" => "text/x-c",
        "cpp" | "c++" | "cc" | "cxx" | "hpp" => "text/x-c++",
        "java" | "kotlin" | "kt" => "text/x-java",
        "ruby" | "rb" => "text/x-ruby",
        "sh" | "bash" | "zsh" | "fish" | "shell" | "console" => "text/x-shellscript",
        "toml" => "text/x-toml",
        "yaml" | "yml" => "text/x-yaml",
        "json" | "jsonc" | "jsonl" => "application/json",
        "html" | "htm" | "xml" | "svg" | "plist" => "text/html",
        "css" => "text/css",
        "sql" => "text/x-sql",
        "lua" | "luau" => "text/x-lua",
        "glsl" | "wgsl" | "metal" | "hlsl" | "frag" | "vert" | "shader" => "text/x-shader",
        "nix" => "text/x-nix",
        _ => return None,
    })
}

/// Whether the tokenizer knows `mime` (the toggle is drawn only for these).
pub fn colors(mime: &str) -> bool {
    lang_for(mime).is_some()
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Whether `word` is one of `list`'s space-separated words.
fn listed(list: &str, word: &str, any_case: bool) -> bool {
    list.split_ascii_whitespace()
        .any(|w| w == word || any_case && w.eq_ignore_ascii_case(word))
}

/// Runs pushed in order, a run that continues the last one's ink joining it.
#[derive(Default)]
struct Runs(Vec<CodeRun>);

impl Runs {
    fn push(&mut self, range: Range<usize>, ink: CodeInk) {
        if range.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some((last, was)) if *was == ink && last.end == range.start => last.end = range.end,
            _ => self.0.push((range, ink)),
        }
    }
}

/// `text` cut into runs of one ink each, in order, covering every byte, neighbours never the same ink. A type the
/// tokenizer does not know is one plain run.
pub fn runs(mime: &str, text: &str) -> Vec<CodeRun> {
    let Some(lang) = lang_for(mime) else {
        return plain(text);
    };
    let bytes = text.as_bytes();
    let mut out = Runs::default();
    let mut at = 0;
    while at < bytes.len() {
        let (len, ink) = token(lang, text, at);
        out.push(at..at + len, ink);
        at += len;
    }
    if out.0.is_empty() {
        return plain(text);
    }
    out.0
}

/// The token at `at`: its length in bytes (at least one character) and its ink.
fn token(lang: &Lang, text: &str, at: usize) -> (usize, CodeInk) {
    let bytes = text.as_bytes();
    let rest = &text[at..];
    let b = bytes[at];
    if let Some((open, close)) = lang.block.iter().find(|(open, _)| rest.starts_with(open)) {
        let end = rest[open.len()..]
            .find(close)
            .map_or(rest.len(), |i| open.len() + i + close.len());
        return (end, CodeInk::Comment);
    }
    let shell_hash = lang.shell && at > 0 && matches!(bytes[at - 1], b'$' | b'{');
    if lang.line.iter().any(|l| rest.starts_with(l)) && !shell_hash {
        return (rest.find('\n').unwrap_or(rest.len()), CodeInk::Comment);
    }
    if let Some(quote) = lang.quotes.iter().find(|q| rest.starts_with(**q))
        && let Some(end) = string_end(lang, rest, quote)
    {
        return (end, CodeInk::Text);
    }
    if lang.tags {
        // `<` or `</` plain, then the tag's name a kind
        if b == b'<' {
            return (
                1 + usize::from(rest.as_bytes().get(1) == Some(&b'/')),
                CodeInk::Plain,
            );
        }
        let opened = text[..at].ends_with('<') || text[..at].ends_with("</");
        if opened && b.is_ascii_alphabetic() {
            let len = rest
                .bytes()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b':'))
                .count();
            return (len, CodeInk::Kind);
        }
    }
    if b.is_ascii_digit() && (at == 0 || !word_byte(bytes[at - 1])) {
        let mut end = 1;
        while end < rest.len() {
            let c = rest.as_bytes()[end];
            let point = c == b'.' && rest.as_bytes().get(end + 1).is_some_and(u8::is_ascii_digit);
            if word_byte(c) || point {
                end += 1;
            } else {
                break;
            }
        }
        return (end, CodeInk::Number);
    }
    // a word; a leading `#`, `@` or `!` keeps its word (`#include`, `@media`, `!important`)
    let lead = usize::from(
        matches!(b, b'#' | b'@' | b'!')
            && rest.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic),
    );
    if b.is_ascii_alphabetic() || b == b'_' || lead == 1 {
        let mut end = lead + 1;
        while end < rest.len() {
            let c = rest.as_bytes()[end];
            if word_byte(c) || c == b'-' && lang.dashes {
                end += 1;
            } else {
                break;
            }
        }
        // Ruby's `defined?`
        if rest.as_bytes().get(end) == Some(&b'?') && listed(lang.keywords, &rest[..=end], false) {
            end += 1;
        }
        let word = &rest[..end];
        if lead == 1 && !listed(lang.keywords, word, lang.any_case) {
            // a `#` or `@` that is not a keyword's goes alone
            return (1, CodeInk::Plain);
        }
        let ink = if listed(lang.keywords, word, lang.any_case) {
            CodeInk::Keyword
        } else if listed(lang.kinds, word, lang.any_case)
            || lang.capital_kinds && word.len() > 1 && word.as_bytes()[0].is_ascii_uppercase()
        {
            CodeInk::Kind
        } else {
            CodeInk::Plain
        };
        return (end, ink);
    }
    (
        rest.chars().next().map_or(1, char::len_utf8),
        CodeInk::Plain,
    )
}

fn plain(text: &str) -> Vec<CodeRun> {
    vec![(0..text.len(), CodeInk::Plain)]
}

/// Where the string `quote` opens at the start of `rest` ends (past its closing quote; the line's end when it never
/// closes, a multi-line one's at the text's end), or `None` when the quote opens no string here (Rust's `'a`).
fn string_end(lang: &Lang, rest: &str, quote: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let raw = lang.raw.contains(&quote);
    let multi = quote.len() > 1 || quote == "`";
    // Rust's `'`: a character literal closes within one character or one escape, else it is a lifetime
    let short = lang.short_quote && quote == "'";
    let mut i = quote.len();
    while i < bytes.len() {
        if rest[i..].starts_with(quote) {
            let inside = &rest[quote.len()..i];
            if short && inside.chars().count() > 1 && !inside.starts_with('\\') {
                return None;
            }
            return Some(i + quote.len());
        }
        let b = bytes[i];
        if b == b'\n' && !multi {
            return if short { None } else { Some(i) };
        }
        if short && i > 10 {
            return None;
        }
        if b == b'\\' && !raw {
            i += 1;
        }
        i += rest[i..].chars().next().map_or(1, char::len_utf8);
    }
    if short {
        return None;
    }
    Some(bytes.len())
}

/// The ink drawn on `theme`'s code box: a token of the theme's own (keywords the series' violet, strings its green,
/// numbers its amber, type names its sky, comments the quiet echo), moved toward the text's color until it reads at
/// 4.5:1 on the box's ground, so a light theme's file keeps its code readable.
pub fn ink_color(theme: &Theme, ink: CodeInk) -> Rgba {
    ink_on(theme, ink, &theme.color.page)
}

/// [`ink_color`] on another ground (a conversation log's code box is the theme's card color).
pub fn ink_on(theme: &Theme, ink: CodeInk, ground: &str) -> Rgba {
    let k = &theme.conversation;
    let series = |n: usize, or: &str| {
        k.panel_series
            .get(n)
            .cloned()
            .unwrap_or_else(|| or.to_string())
    };
    let token = match ink {
        CodeInk::Plain => return hex(&k.assistant_text),
        CodeInk::Keyword => series(4, "#c4b5fd"),
        CodeInk::Text => series(2, "#6ee7b7"),
        CodeInk::Number => series(1, "#fcd34d"),
        CodeInk::Kind => series(0, "#6FD3FF"),
        CodeInk::Comment => k.user_echo.clone(),
    };
    readable(&token, &k.assistant_text, ground)
}

/// `token` moved toward `text` in tenths until it reads at 4.5:1 on `ground` (the text's own color at the last).
pub fn readable(token: &str, text: &str, ground: &str) -> Rgba {
    let on = hex(ground);
    for tenth in 0..=10 {
        let c = mix(token, text, tenth as f32 / 10.0);
        if contrast(c, on) >= 4.5 {
            return c;
        }
    }
    hex(text)
}

/// A text file's drawn part.
#[derive(Clone, Debug, PartialEq)]
pub struct Bounded {
    /// The lines drawn (each with its newline but perhaps the last).
    pub text: String,
    pub shown_lines: usize,
    /// The lines past the cut.
    pub more_lines: usize,
    /// The last line drawn was cut inside (one line over the byte bound).
    pub cut_line: bool,
}

/// The first `max_lines` lines of `bytes` within `max_bytes` (cut on a line where it can be, else inside the one
/// line, never inside a character), and how many lines are left.
pub fn bound_text(bytes: &[u8], max_lines: usize, max_bytes: usize) -> Bounded {
    let total = bytes.iter().filter(|b| **b == b'\n').count()
        + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
    let mut end = 0;
    let mut shown = 0;
    let mut cut_line = false;
    while shown < max_lines && end < bytes.len() {
        let line_end = bytes[end..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |at| end + at + 1);
        if line_end > max_bytes {
            if shown == 0 {
                end = max_bytes.min(bytes.len());
                shown = 1;
                cut_line = true;
            }
            break;
        }
        end = line_end;
        shown += 1;
    }
    let mut text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    if cut_line {
        // a cut inside a character leaves a replacement mark: drop it
        while text.ends_with('\u{fffd}') && !bytes[..end].ends_with("\u{fffd}".as_bytes()) {
            text.pop();
        }
    }
    Bounded {
        text,
        shown_lines: shown,
        more_lines: total.saturating_sub(shown),
        cut_line,
    }
}

/// `runs`' colored ones as GPUI's highlights over the first `len` bytes (the text drawn, its last newline cut).
pub fn highlights(
    theme: &Theme,
    runs: &[CodeRun],
    len: usize,
) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    runs.iter()
        .filter(|(range, ink)| *ink != CodeInk::Plain && range.start < len)
        .map(|(range, ink)| {
            let color: Hsla = ink_color(theme, *ink).into();
            (
                range.start..range.end.min(len),
                HighlightStyle {
                    color: Some(color),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}
