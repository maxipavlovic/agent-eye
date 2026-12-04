//! The programs a shell line runs, by bare name, for `program_day`. A line is split where the
//! shell would start another command (`&&`, `||`, `;`, `|`, `|&`, `&`, a new line), outside quotes,
//! and the first word of each part names its program. Nothing else of the line is kept: no
//! argument, path or flag ever leaves this function.
//!
//! A program either starts a command (it follows `&&`, `||`, `;`, `&` or a new line, or is the
//! line's first) or only filters one: it comes after a `|` or `|&`, as `head` does in `git log |
//! head`. The line reports both, so the counts can rank programs by what starts each command.
//!
//! What is not a program is skipped: `cd`, variable assignments, redirections, the keywords that
//! only start a clause (`do`, `then`, ...), the body of a heredoc, and the wrappers that run another
//! command (`env`, `sudo`, `timeout`, `time`, `nice`, `nohup`, `stdbuf`, `command`, `builtin`,
//! `noglob`, `xargs`, `rtk`), whose own command is the program. Runners such as `npx` or `docker
//! exec` stay programs. A path or a local script is no name to keep: it becomes `(script)`.

/// What a path, a local script or a name that is too long becomes.
pub const SCRIPT: &str = "(script)";
/// The longest name kept.
const MAX_NAME: usize = 32;
/// File endings of a local script or program: a word that ends in one is `(script)`.
const SCRIPT_EXTENSIONS: [&str; 14] = [
    "sh", "bash", "zsh", "py", "rb", "js", "mjs", "cjs", "ts", "pl", "php", "lua", "ps1", "exe",
];
/// Words that only start a clause: the command follows them.
const CLAUSE_STARTS: [&str; 9] = [
    "if", "then", "else", "elif", "while", "until", "do", "!", "{",
];
/// Words that are the shell's own syntax: a part that starts with one runs nothing.
const SYNTAX: [&str; 12] = [
    "for", "select", "case", "done", "fi", "esac", "}", "function", "[", "[[", "break", "continue",
];
/// Shell builtins that change the shell, not run a program: they start no command worth counting.
const BUILTINS: [&str; 17] = [
    "cd", "pushd", "popd", "export", "unset", "set", "source", ".", "alias", "unalias", "local",
    "declare", "readonly", "shift", "trap", "true", "false",
];
/// The programs that only run another command.
const WRAPPERS: [&str; 12] = [
    "env", "sudo", "rtk", "timeout", "time", "nice", "nohup", "stdbuf", "command", "builtin",
    "noglob", "xargs",
];
/// Stands in a word for a command substitution, whose commands are read apart.
const SUBSTITUTION: char = '\u{1}';

/// The programs of one shell line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Programs {
    /// Every program the line runs, each once, in the order their commands end.
    pub all: Vec<String>,
    /// The programs that start a command somewhere in the line, each once: not those that only
    /// come after a pipe. A program that does both is in this list too.
    pub starts: Vec<String>,
}

/// The programs of a shell line.
pub fn programs(line: &str) -> Programs {
    let mut out = Programs::default();
    for seg in segments(line) {
        let Some(p) = program_of(&seg.words) else {
            continue;
        };
        if !seg.piped && !out.starts.contains(&p) {
            out.starts.push(p.clone());
        }
        if !out.all.contains(&p) {
            out.all.push(p);
        }
    }
    out
}

/// One command of a line: its words, quotes taken off, and whether a pipe feeds it.
struct Segment {
    words: Vec<String>,
    piped: bool,
}

/// Every command of the text. A command substitution is a command of its own, and starts one even
/// inside a pipeline.
fn segments(src: &str) -> Vec<Segment> {
    let chars: Vec<char> = src.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        at: 0,
        segs: vec![],
        cur: vec![],
        word: String::new(),
        in_word: false,
        after_pipe: false,
        heredocs: vec![],
    };
    lexer.run();
    lexer.segs
}

struct Lexer<'a> {
    chars: &'a [char],
    at: usize,
    segs: Vec<Segment>,
    cur: Vec<String>,
    word: String,
    in_word: bool,
    /// A `|` was read and the command it feeds has not ended yet. It stays through the line
    /// breaks and brackets that come before that command.
    after_pipe: bool,
    /// Heredocs opened on the line being read: the delimiter, and whether `<<-` strips tabs.
    heredocs: Vec<(String, bool)>,
}

impl Lexer<'_> {
    fn peek(&self, n: usize) -> Option<char> {
        self.chars.get(self.at + n).copied()
    }

    fn end_word(&mut self) {
        if self.in_word {
            self.cur.push(std::mem::take(&mut self.word));
            self.in_word = false;
        }
    }

    fn end_segment(&mut self) {
        self.end_word();
        if !self.cur.is_empty() {
            self.segs.push(Segment {
                words: std::mem::take(&mut self.cur),
                piped: std::mem::take(&mut self.after_pipe),
            });
        }
    }

    fn push(&mut self, c: char) {
        self.word.push(c);
        self.in_word = true;
    }

    fn run(&mut self) {
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => match self.peek(1) {
                    Some('\n') => self.at += 2,
                    Some(next) => {
                        self.push(next);
                        self.at += 2;
                    }
                    None => self.at += 1,
                },
                '\'' => self.single_quoted(),
                '"' => self.double_quoted(),
                '`' => self.backticks(),
                '$' if self.peek(1) == Some('(') => self.substitution(2),
                '<' | '>' if self.peek(1) == Some('(') => self.substitution(2),
                '#' if !self.in_word => self.skip_line(),
                ' ' | '\t' | '\r' => {
                    self.end_word();
                    self.at += 1;
                }
                '\n' => {
                    self.end_segment();
                    self.at += 1;
                    self.skip_heredoc_bodies();
                }
                // `name()` starts a function definition: the name is no program
                '(' if self.peek(1) == Some(')')
                    && self.cur.len() + usize::from(self.in_word) <= 1 =>
                {
                    self.word.clear();
                    self.in_word = false;
                    self.cur.clear();
                    self.at += 2;
                }
                ';' | '(' | ')' => {
                    self.end_segment();
                    self.at += 1;
                }
                '|' => {
                    self.end_segment();
                    // `||` is "or", the only one of these that does not pipe
                    self.after_pipe = self.peek(1) != Some('|');
                    self.at += if matches!(self.peek(1), Some('|' | '&')) {
                        2
                    } else {
                        1
                    };
                }
                '&' => self.ampersand(),
                '<' if self.peek(1) == Some('<') && self.peek(2) != Some('<') => self.heredoc(),
                _ => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
        self.end_segment();
    }

    /// `&&` and a lone `&` end a command; `2>&1`, `>&2` and `&>file` are redirections.
    fn ampersand(&mut self) {
        let redirect = self.at > 0 && matches!(self.chars[self.at - 1], '>' | '<')
            || self.peek(1) == Some('>');
        if redirect {
            self.push('&');
            self.at += 1;
            return;
        }
        self.end_segment();
        self.at += if self.peek(1) == Some('&') { 2 } else { 1 };
    }

    fn skip_line(&mut self) {
        while self.peek(0).is_some_and(|c| c != '\n') {
            self.at += 1;
        }
    }

    fn single_quoted(&mut self) {
        self.in_word = true;
        self.at += 1;
        while let Some(c) = self.peek(0) {
            self.at += 1;
            if c == '\'' {
                return;
            }
            self.word.push(c);
        }
    }

    fn double_quoted(&mut self) {
        self.in_word = true;
        self.at += 1;
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.at += 1;
                    return;
                }
                '\\' => {
                    if let Some(next) = self.peek(1) {
                        self.word.push(next);
                    }
                    self.at += 2;
                }
                '$' if self.peek(1) == Some('(') => self.substitution(2),
                '`' => self.backticks(),
                _ => {
                    self.word.push(c);
                    self.at += 1;
                }
            }
        }
    }

    fn backticks(&mut self) {
        self.at += 1;
        let start = self.at;
        while self.peek(0).is_some_and(|c| c != '`') {
            self.at += 1;
        }
        let inner: String = self.chars[start..self.at].iter().collect();
        self.at += 1;
        self.inner(&inner);
    }

    /// `$(...)`, `<(...)` and `>(...)`; `$((...))` is arithmetic and holds no command.
    fn substitution(&mut self, open: usize) {
        let arithmetic = self.chars[self.at] == '$' && self.peek(2) == Some('(');
        self.at += open;
        let start = self.at;
        let mut depth = 1;
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => self.at += 1,
                '\'' | '"' => {
                    self.at += 1;
                    while self.peek(0).is_some_and(|q| q != c) {
                        self.at += usize::from(self.peek(0) == Some('\\')) + 1;
                    }
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            self.at += 1;
        }
        let end = self.at.min(self.chars.len());
        self.at += 1;
        if arithmetic {
            self.push(SUBSTITUTION);
            return;
        }
        let inner: String = self.chars[start..end].iter().collect();
        self.inner(&inner);
    }

    /// The commands of a substitution join the others; the word that holds it is no program name.
    fn inner(&mut self, text: &str) {
        self.segs.extend(segments(text));
        self.push(SUBSTITUTION);
    }

    /// `<<EOF`, `<<-EOF`, `<<'EOF'`: remember the delimiter, whose body is skipped at the next
    /// new line.
    fn heredoc(&mut self) {
        self.at += 2;
        let strip = self.peek(0) == Some('-');
        if strip {
            self.at += 1;
        }
        while matches!(self.peek(0), Some(' ' | '\t')) {
            self.at += 1;
        }
        let mut delim = String::new();
        while let Some(c) = self.peek(0) {
            match c {
                '\'' | '"' | '\\' => self.at += 1,
                c if c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '<' | '>') => {
                    break
                }
                c => {
                    delim.push(c);
                    self.at += 1;
                }
            }
        }
        self.end_word();
        if !delim.is_empty() {
            self.heredocs.push((delim, strip));
        }
    }

    /// Skip the lines of the heredocs the line just read opened, up to their delimiters.
    fn skip_heredoc_bodies(&mut self) {
        for (delim, strip) in std::mem::take(&mut self.heredocs) {
            while self.at < self.chars.len() {
                let start = self.at;
                self.skip_line();
                let line: String = self.chars[start..self.at].iter().collect();
                self.at += 1;
                let line = if strip {
                    line.trim_start_matches('\t')
                } else {
                    &line
                };
                if line.trim_end() == delim {
                    break;
                }
            }
        }
    }
}

/// Is the word a variable assignment (`FOO=1`, `PATH+=x`)?
fn is_assignment(w: &str) -> bool {
    let Some((name, _)) = w.split_once('=') else {
        return false;
    };
    let name = name.strip_suffix('+').unwrap_or(name);
    let mut cs = name.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Is the word a redirection (`2>&1`, `>out`, `>>log`, `<in`, `&>all`)? `Some(true)` when its
/// target is the next word (`>`, `2>>`, `<`), `Some(false)` when the word holds it.
fn redirection(w: &str) -> Option<bool> {
    let rest = w.trim_start_matches(|c: char| c.is_ascii_digit());
    if !rest.starts_with(['>', '<']) && !rest.starts_with("&>") {
        return None;
    }
    Some(rest.trim_start_matches(['>', '<', '&']).is_empty())
}

/// The options of a wrapper that take a value of their own as the next word.
fn takes_value(wrapper: &str, opt: &str) -> bool {
    let list: &[&str] = match wrapper {
        "sudo" => &["-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U"],
        "env" => &["-u", "-C", "-S"],
        "timeout" => &["-s", "-k"],
        "nice" => &["-n"],
        "stdbuf" => &["-i", "-o", "-e"],
        "xargs" => &["-n", "-I", "-P", "-L", "-d", "-E", "-s", "-a", "-J"],
        _ => &[],
    };
    list.contains(&opt)
}

/// What a word that may run another command does to the command it starts.
enum Wrapper {
    /// Not a wrapper: the word is the program.
    Not,
    /// A wrapper: this many words (its own, its options, a duration) come before the command it
    /// runs.
    Skip(usize),
    /// A wrapper that only looks something up and runs nothing (`command -v git`).
    Lookup,
}

/// The program the words of one command run, None when it runs none that is kept.
fn program_of(words: &[String]) -> Option<String> {
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if let Some(target_follows) = redirection(w) {
            i += 1 + usize::from(target_follows);
        } else if is_assignment(w) || CLAUSE_STARTS.contains(&w) {
            i += 1;
        } else if BUILTINS.contains(&w) || SYNTAX.contains(&w) {
            return None;
        } else {
            match wrapper(&words[i..]) {
                Wrapper::Skip(n) => i += n,
                Wrapper::Lookup => return None,
                Wrapper::Not => return name(w),
            }
        }
    }
    None
}

/// Read the wrapper `words` starts with, if it does.
fn wrapper(words: &[String]) -> Wrapper {
    let w = words[0].as_str();
    if !WRAPPERS.contains(&w) {
        return Wrapper::Not;
    }
    // RTK's pass-through: `rtk proxy <command>`, `rtk bypass <command>`
    if w == "rtk" && matches!(words.get(1).map(String::as_str), Some("proxy" | "bypass")) {
        return Wrapper::Skip(2);
    }
    let mut n = 1;
    while let Some(next) = words.get(n).map(String::as_str) {
        if w == "command" && matches!(next, "-v" | "-V") {
            return Wrapper::Lookup;
        }
        if next.starts_with('-') && next.len() > 1 {
            n += 1 + usize::from(takes_value(w, next));
        } else if matches!(w, "env" | "sudo") && is_assignment(next) {
            n += 1;
        } else {
            break;
        }
    }
    // `timeout` takes its duration before the command
    if w == "timeout" && n < words.len() {
        n += 1;
    }
    Wrapper::Skip(n)
}

/// The name a program word is kept under, None for a word that is not a program name.
fn name(w: &str) -> Option<String> {
    if w.contains(SUBSTITUTION) || w.is_empty() {
        return None;
    }
    if w.contains('/') || w.starts_with('~') {
        return Some(SCRIPT.into());
    }
    let bare = w
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
    if !bare || w.starts_with('-') || w.chars().all(|c| c == '.' || c.is_ascii_digit()) {
        return None;
    }
    let script = w.len() > MAX_NAME
        || w.rsplit_once('.')
            .is_some_and(|(_, ext)| SCRIPT_EXTENSIONS.contains(&ext));
    Some(if script { SCRIPT.into() } else { w.into() })
}

#[cfg(test)]
mod tests;
