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
//! only start a clause (`do`, `then`, ...), the body of a heredoc, the patterns of a `case` arm
//! (`NONE)`, `a|b)`), arithmetic (`((i++))`, though a command substitution in it runs), the words
//! of an array (`names=(a b)`), the call of a function the line defines (but not `command NAME`
//! or `builtin NAME`, which skip the function), and the wrappers that run another command (`env`,
//! `sudo`, `timeout`, `time`, `nice`, `nohup`, `stdbuf`, `command`, `builtin`, `noglob`, `xargs`,
//! `rtk`), whose own command is the program. An array the line assigns and then runs
//! (`cmd=(git log); "${cmd[@]}"`) is read as the words it holds. Runners such as `npx` or
//! `docker exec` stay programs. A path or a local script is no name to keep: it becomes `(script)`.

use std::collections::HashMap;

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
const SYNTAX: [&str; 11] = [
    "for", "select", "case", "done", "fi", "esac", "}", "[", "[[", "break", "continue",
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
    let (segs, functions) = segments(line);
    for seg in segs {
        let Some(p) = program_of(&seg.words, &functions) else {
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

/// Every command of the text, and the names of the functions the text defines (their calls are no
/// program). A command substitution is a command of its own, and starts one even inside a
/// pipeline.
fn segments(src: &str) -> (Vec<Segment>, Vec<String>) {
    let chars: Vec<char> = src.chars().collect();
    let mut lexer = Lexer::new(&chars, Inside::Top);
    lexer.run();
    (lexer.segs, lexer.functions)
}

/// What a lexer reads: the text of a line, or what lies between the brackets of a command
/// substitution or of an array, which a `)` closes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Inside {
    Top,
    /// `$( ... )`, `<( ... )` and `>( ... )`: its commands are commands of the line.
    Substitution,
    /// `name=( ... )`: its words are values, no command. Only the substitutions in it run.
    Array,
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
    inside: Inside,
    /// `(` of subshells and groups that are still open.
    parens: usize,
    /// `case` clauses that are still open.
    cases: usize,
    /// Reading the patterns of a case arm (`a|b)`): words that name no command, up to the `)`.
    in_pattern: bool,
    /// Functions the text defines.
    functions: Vec<String>,
    /// The words of the arrays the text assigns, by name.
    arrays: HashMap<String, Vec<String>>,
    /// The words an array lexer has read, which are values (see [`Inside::Array`]).
    values: Vec<String>,
}

impl<'a> Lexer<'a> {
    fn new(chars: &'a [char], inside: Inside) -> Lexer<'a> {
        Lexer {
            chars,
            at: 0,
            segs: vec![],
            cur: vec![],
            word: String::new(),
            in_word: false,
            after_pipe: false,
            heredocs: vec![],
            inside,
            parens: 0,
            cases: 0,
            in_pattern: false,
            functions: vec![],
            arrays: HashMap::new(),
            values: vec![],
        }
    }

    fn peek(&self, n: usize) -> Option<char> {
        self.chars.get(self.at + n).copied()
    }

    fn end_word(&mut self) {
        if !self.in_word {
            return;
        }
        let w = std::mem::take(&mut self.word);
        self.in_word = false;
        if self.in_pattern && w == "esac" {
            // the last arm was closed by `;;`, and the clause ends
            self.cases = self.cases.saturating_sub(1);
            self.in_pattern = false;
            self.cur.clear();
            return;
        }
        self.cur.push(w);
        // `case WORD in`: the words up to the next `)` are the patterns of an arm
        let rest: Vec<&String> = self
            .cur
            .iter()
            .skip_while(|w| CLAUSE_STARTS.contains(&w.as_str()))
            .collect();
        if !self.in_pattern && rest.len() == 3 && rest[0] == "case" && rest[2] == "in" {
            self.cases += 1;
            self.in_pattern = true;
            self.cur.clear();
        }
    }

    fn end_segment(&mut self) {
        self.end_word();
        if self.inside == Inside::Array {
            self.values.append(&mut self.cur);
            return;
        }
        if self.cur.is_empty() {
            return;
        }
        match self.cur.first().map(String::as_str) {
            // the clause ends with its last arm's command
            Some("esac") => self.cases = self.cases.saturating_sub(1),
            Some("function") => {
                if let Some(name) = self.cur.get(1) {
                    self.functions.push(name.trim_end_matches("()").to_string());
                }
            }
            _ => {}
        }
        let words = std::mem::take(&mut self.cur);
        self.segs.push(Segment {
            words: self.expand_arrays(words),
            piped: std::mem::take(&mut self.after_pipe),
        });
    }

    /// The words of a command with each `${NAME[@]}` of an array the text has assigned replaced
    /// by the words the array holds, as the shell does: `cmd=(git log); "${cmd[@]}"` runs `git`.
    fn expand_arrays(&self, words: Vec<String>) -> Vec<String> {
        if self.arrays.is_empty() {
            return words;
        }
        words
            .into_iter()
            .flat_map(|w| {
                let held = w
                    .strip_prefix("${")
                    .and_then(|w| w.strip_suffix("[@]}"))
                    .and_then(|name| self.arrays.get(name));
                held.cloned().unwrap_or_else(|| vec![w])
            })
            .collect()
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
                // the patterns of an arm may go over several lines
                '\n' if self.in_pattern => {
                    self.end_word();
                    self.at += 1;
                }
                '\n' => {
                    self.end_segment();
                    self.at += 1;
                    self.skip_heredoc_bodies();
                }
                // `name()` starts a function definition: the name is no program
                '(' if !self.in_pattern
                    && self.peek(1) == Some(')')
                    && self.cur.len() + usize::from(self.in_word) <= 1 =>
                {
                    let name = if self.in_word {
                        std::mem::take(&mut self.word)
                    } else {
                        self.cur.first().cloned().unwrap_or_default()
                    };
                    self.functions.push(name);
                    self.in_word = false;
                    self.cur.clear();
                    self.at += 2;
                }
                // `((...))` is arithmetic, which runs no command (but a substitution in it does)
                '(' if !self.in_pattern && self.arithmetic_end().is_some() => {
                    self.end_word();
                    self.at += 2;
                    self.arithmetic();
                    // what the body left in the word (substitutions) is no part of a command
                    self.word.clear();
                    self.in_word = false;
                }
                // `name=( ... )`: an array, whose words are values
                '(' if !self.in_pattern && self.in_word && is_assignment(&self.word) => {
                    self.array();
                }
                '(' if self.in_pattern => self.at += 1,
                '(' => {
                    self.parens += 1;
                    self.end_segment();
                    self.at += 1;
                }
                ')' => {
                    self.end_word();
                    if self.in_pattern {
                        // the patterns of an arm end: its commands follow
                        self.cur.clear();
                        self.in_pattern = false;
                        self.at += 1;
                    } else if self.inside != Inside::Top && self.parens == 0 {
                        // the end of the substitution or array this lexer reads
                        self.end_segment();
                        return;
                    } else {
                        self.parens = self.parens.saturating_sub(1);
                        self.end_segment();
                        self.at += 1;
                    }
                }
                ';' => {
                    self.end_segment();
                    // `;;`, `;&` and `;;&` end the arm of a case clause: the next one's patterns follow
                    let end = match (self.peek(1), self.peek(2)) {
                        (Some(';'), Some('&')) => 3,
                        (Some(';' | '&'), _) => 2,
                        _ => 1,
                    };
                    if self.cases > 0 && end > 1 {
                        self.in_pattern = true;
                    }
                    self.at += end;
                }
                '|' if self.in_pattern => {
                    self.end_word();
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

    /// `$(...)`, `<(...)` and `>(...)`; `$((...))` is arithmetic.
    fn substitution(&mut self, open: usize) {
        let arithmetic = self.chars[self.at] == '$' && self.peek(2) == Some('(');
        self.at += open;
        if arithmetic {
            self.at += 1;
            self.arithmetic();
        } else {
            self.nested(Inside::Substitution);
        }
        self.push(SUBSTITUTION);
    }

    /// The body of arithmetic (`((...))`, `$((...))`), read from just after its `((` to just
    /// after its `))`. Its words are numbers, names and operators, none of them a command, but a
    /// command substitution in it runs.
    fn arithmetic(&mut self) {
        let mut depth = 0;
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => self.at += 2,
                '\'' => self.single_quoted(),
                '"' => self.double_quoted(),
                '`' => self.backticks(),
                '$' if self.peek(1) == Some('(') => self.substitution(2),
                '(' => {
                    depth += 1;
                    self.at += 1;
                }
                ')' if depth > 0 => {
                    depth -= 1;
                    self.at += 1;
                }
                // the `))` that closes it
                ')' => {
                    self.at += if self.peek(1) == Some(')') { 2 } else { 1 };
                    return;
                }
                _ => self.at += 1,
            }
        }
    }

    /// Read what lies between the brackets just opened with a lexer of its own, which knows the
    /// quotes, heredocs and `case` patterns that hide a `)`, and go on after the one that closes
    /// them. The commands it finds join the others. What it kept as values (an array's words) is
    /// given back.
    fn nested(&mut self, inside: Inside) -> Vec<String> {
        let mut lexer = Lexer::new(&self.chars[self.at.min(self.chars.len())..], inside);
        lexer.functions = self.functions.clone();
        lexer.arrays = self.arrays.clone();
        lexer.run();
        self.segs.extend(lexer.segs);
        self.at += lexer.at + 1;
        lexer.values
    }

    /// `name=( ... )`: the words of the array are values, no command; a substitution among them
    /// runs. They are kept, for the line that runs the array as a command.
    fn array(&mut self) {
        let name = self.word.split('=').next().unwrap_or_default();
        let append = name.ends_with('+');
        let name = name.trim_end_matches('+').to_string();
        self.at += 1;
        let values = self.nested(Inside::Array);
        let held = self.arrays.entry(name).or_default();
        if !append {
            held.clear();
        }
        held.extend(values);
        self.push(SUBSTITUTION);
    }

    /// Where the `))` that closes the `((` at the cursor ends, when it is arithmetic (`((i++))`,
    /// `(( n = (1 + 2) * 3 ))`). Two groups side by side, `((cd a) && (cd b))`, are not.
    fn arithmetic_end(&self) -> Option<usize> {
        if self.peek(1) != Some('(') {
            return None;
        }
        let mut depth = 2;
        let mut at = self.at + 2;
        while let Some(&c) = self.chars.get(at) {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 1 {
                        return (self.chars.get(at + 1) == Some(&')')).then_some(at + 2);
                    }
                }
                '\\' => at += 1,
                '\'' | '"' => {
                    at += 1;
                    while self.chars.get(at).is_some_and(|&q| q != c) {
                        at += 1;
                    }
                }
                _ => {}
            }
            at += 1;
        }
        None
    }

    /// The commands of a backtick substitution join the others; the word that holds it is no
    /// program name.
    fn inner(&mut self, text: &str) {
        self.segs.extend(segments(text).0);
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

/// The program the words of one command run, None when it runs none that is kept. The call of one
/// of `functions` is no program, unless `command` or `builtin` was put before it: they skip the
/// function and run the program of that name.
fn program_of(words: &[String], functions: &[String]) -> Option<String> {
    let mut skips_functions = false;
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        if let Some(target_follows) = redirection(w) {
            i += 1 + usize::from(target_follows);
        } else if is_assignment(w) || CLAUSE_STARTS.contains(&w) {
            i += 1;
        } else if w == "function" {
            // `function name { ... }`: the keyword and the name, then the body
            i += 2;
        } else if BUILTINS.contains(&w) || SYNTAX.contains(&w) {
            return None;
        } else {
            match wrapper(&words[i..]) {
                Wrapper::Skip(n) => {
                    skips_functions |= matches!(w, "command" | "builtin");
                    i += n;
                }
                Wrapper::Lookup => return None,
                Wrapper::Not => {
                    return name(w).filter(|p| skips_functions || !functions.contains(p));
                }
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
