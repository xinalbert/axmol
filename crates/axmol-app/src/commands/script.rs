mod metadata;

use std::{
    ffi::OsString,
    fmt::{self, Write as _},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use self::metadata::{COMMANDS, Spec};
use super::{Command, Outcome, Session};

/// A parsed console invocation. Its parameters borrow from the parsed words.
pub enum Invocation<'a> {
    Command(Command<'a>),
    Help(String),
    Run(&'a Path),
}

/// Tokenizes one script or console line, preserving spaces inside quotes.
///
/// # Errors
///
/// Reports an unterminated quoted argument.
pub fn parse_line(line: &str) -> Result<Vec<String>, String> {
    let mut chars = line.chars().peekable();
    let mut words = Vec::new();
    while let Some(first) = chars.next() {
        if first.is_whitespace() {
            continue;
        }
        if first == '#' && words.is_empty() {
            break;
        }
        let mut word = String::new();
        let mut next = Some(first);
        while let Some(ch) = next {
            match ch {
                '\'' | '"' => loop {
                    match chars.next() {
                        Some(c) if c == ch => break,
                        Some('\\') if chars.peek().is_some_and(|&c| c == ch || c == '\\') => {
                            if let Some(escaped) = chars.next() {
                                word.push(escaped);
                            }
                        }
                        Some(c) => word.push(c),
                        None => return Err("unterminated quoted argument".to_owned()),
                    }
                },
                c if c.is_whitespace() => break,
                c => word.push(c),
            }
            next = chars.next();
        }
        words.push(word);
    }
    Ok(words)
}

impl<'a> Invocation<'a> {
    /// Resolves a console command including help and script dispatch.
    ///
    /// # Errors
    ///
    /// Reports unknown commands, arguments or help topics.
    pub fn parse(words: &'a [String], prefix: &str) -> Result<Self, String> {
        match words.first().map(String::as_str) {
            None => help("", prefix).map(Self::Help),
            Some("help" | "--help" | "-h") => help(&words[1..].join(" "), prefix).map(Self::Help),
            Some("run") => match &words[1..] {
                [file] => Ok(Self::Run(Path::new(file))),
                _ => Err(format!("usage: {prefix}run SCRIPT")),
            },
            Some(_) => parse_command(words).map(Self::Command),
        }
    }
}

fn parse_command(words: &[String]) -> Result<Command<'_>, String> {
    for spec in COMMANDS {
        let mut components = spec.name.split_whitespace();
        let mut args = words.iter();
        if components.all(|component| args.next().is_some_and(|word| word == component)) {
            return spec
                .parse(args.as_slice())
                .map_err(|error| format!("{error}\nusage: {}", spec.usage()));
        }
    }
    let len = if words.first().is_some_and(|first| {
        matches!(
            first.as_str(),
            "measure" | "view" | "export" | "delete" | "atom" | "residue" | "bond"
        )
    }) {
        2
    } else {
        1
    };
    Err(unknown_topic(&words[..words.len().min(len)].join(" ")))
}

/// Renders shared command help, with an optional prefix on the usage and examples.
///
/// # Errors
///
/// Reports unknown topics with a suggested spelling.
pub fn help(topic: &str, prefix: &str) -> Result<String, String> {
    if topic.is_empty() {
        let mut output = format!("AXMol commands\n\nUse {prefix}help COMMAND for details.\n\n");
        for spec in COMMANDS {
            let _ = writeln!(output, "  {:17} {}", spec.name, spec.summary);
        }
        return Ok(output);
    }
    let spec = COMMANDS
        .iter()
        .find(|spec| spec.name == topic)
        .ok_or_else(|| unknown_topic(topic))?;
    let mut output = format!("{}\n\nUsage: {prefix}{}\n\n", spec.summary, spec.usage());
    if let Some((name, description)) = spec.positional {
        let _ = writeln!(output, "  {name}: {description}");
    }
    for option in spec.options {
        let _ = writeln!(output, "  {}: {}", option.flag, option.detail);
    }
    let _ = writeln!(
        output,
        "\nResult: {}\nExample: {prefix}{}",
        spec.result, spec.example
    );
    Ok(output)
}

fn unknown_topic(topic: &str) -> String {
    let closest = COMMANDS
        .iter()
        .min_by_key(|spec| edit_distance(topic, spec.name));
    closest.map_or_else(
        || format!("unknown command {topic:?}"),
        |spec| format!("unknown command {topic:?}; did you mean {:?}?", spec.name),
    )
}

fn edit_distance(typed: &str, name: &str) -> usize {
    let mut row: Vec<_> = (0..=name.len()).collect();
    for (index, typed) in typed.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (column, name) in name.chars().enumerate() {
            let above = row[column + 1];
            row[column + 1] = (above + 1)
                .min(row[column] + 1)
                .min(diagonal + usize::from(typed != name));
            diagonal = above;
        }
    }
    row[name.len()]
}

/// Generates the Markdown reference from the executable command table.
#[must_use]
pub fn reference() -> String {
    let mut output = String::from(
        "# AXMol 命令参考\n\n\
         使用 `axmol run FILE.axm` 执行脚本，使用 `axmol help COMMAND` 查询帮助。桌面控制台使用 `ax help COMMAND`。\
         运行实例见 [Python 快速开始](python-quickstart.md) 和 [桌面命令速查](desktop-commands.md)。\n\n",
    );
    for spec in COMMANDS {
        write_reference(&mut output, spec);
    }
    output.pop();
    output
}

fn write_reference(output: &mut String, spec: &Spec) {
    let _ = write!(
        output,
        "## {}\n\n{}\n\n```text\n{}\n```\n\nPython: `scene.cmd.{}`\n\n",
        spec.name,
        spec.summary,
        spec.usage(),
        spec.python
    );
    if let Some((name, detail)) = spec.positional {
        let _ = writeln!(output, "- `{name}` — {detail}");
    }
    for option in spec.options {
        let _ = writeln!(output, "- `{}` — {}", option.flag, option.detail);
    }
    if spec.positional.is_some() || !spec.options.is_empty() {
        output.push('\n');
    }
    let _ = write!(
        output,
        "{}\n\n```text\n{}\n```\n\n",
        spec.result, spec.example
    );
}

/// A failed script read, syntax check or command.
#[derive(Debug)]
pub struct ScriptError {
    path: PathBuf,
    line: Option<usize>,
    message: String,
    syntax: bool,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.path.display())?;
        if let Some(line) = self.line {
            write!(formatter, ":{line}")?;
        }
        write!(formatter, ": {}", self.message)
    }
}

impl std::error::Error for ScriptError {}

/// Executes a UTF-8 script in order with paths resolved against its directory.
///
/// # Errors
///
/// Reports the first failure and stops. Commands before that line remain applied.
pub fn run_script(
    path: &Path,
    mut execute: impl FnMut(Command<'_>) -> Result<(), String>,
) -> Result<(), ScriptError> {
    let text = fs::read_to_string(path).map_err(|error| ScriptError {
        path: path.to_owned(),
        line: None,
        message: error.to_string(),
        syntax: false,
    })?;
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let error_at = |message, syntax| ScriptError {
            path: path.to_owned(),
            line: Some(index + 1),
            message,
            syntax,
        };
        let words = parse_line(line).map_err(|message| error_at(message, true))?;
        if words.is_empty() {
            continue;
        }
        let command = parse_command(&words).map_err(|message| error_at(message, true))?;
        let result = match command {
            Command::ExportImage { path, figure } => execute(Command::ExportImage {
                path: &parent.join(path),
                figure,
            }),
            Command::Load {
                path,
                name,
                replace,
            } => execute(Command::Load {
                path: &parent.join(path),
                name,
                replace,
            }),
            Command::ExportPng {
                path,
                width,
                height,
                quality,
            } => execute(Command::ExportPng {
                path: &parent.join(path),
                width,
                height,
                quality,
            }),
            _ => execute(command),
        };
        result.map_err(|message| error_at(message, false))?;
    }
    Ok(())
}

const CLI_HELP: &str = "AXMol command scripts\n\nUsage:\n  axmol run SCRIPT\n  axmol help [COMMAND]\n  axmol --help\n\nExample: axmol run crambin.axm\n";
const RUN_HELP: &str = "Usage: axmol run SCRIPT\n\nRun a UTF-8 .axm file with one command per line. Paths are relative to the script.\nExample: axmol run crambin.axm\n";

/// Runs the headless command-line interface and returns its exit status.
pub fn run_cli(args: &[OsString], mut stdout: impl Write, mut stderr: impl Write) -> u8 {
    let result = match args {
        [] => stdout
            .write_all(CLI_HELP.as_bytes())
            .map_err(|error| io_failure(&error)),
        [flag] if flag == "--help" || flag == "-h" => stdout
            .write_all(CLI_HELP.as_bytes())
            .map_err(|error| io_failure(&error)),
        [verb, flag] if verb == "run" && (flag == "--help" || flag == "-h") => stdout
            .write_all(RUN_HELP.as_bytes())
            .map_err(|error| io_failure(&error)),
        [verb, file] if verb == "run" => {
            let mut session = Session::new();
            run_script(Path::new(file), |command| {
                let outcome = session
                    .execute(command)
                    .map_err(|error| error.to_string())?;
                writeln!(stdout, "{outcome}").map_err(|error| error.to_string())
            })
            .map_err(|error| (if error.syntax { 2 } else { 1 }, error.to_string()))
        }
        [verb, flag] if verb == "help" && flag == "--markdown" => stdout
            .write_all(reference().as_bytes())
            .map_err(|error| io_failure(&error)),
        [verb, topics @ ..] if verb == "help" => {
            let topic = topics
                .iter()
                .map(|topic| topic.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ");
            help(&topic, "")
                .map_err(|error| (2, error))
                .and_then(|output| {
                    stdout
                        .write_all(output.as_bytes())
                        .map_err(|error| io_failure(&error))
                })
        }
        _ => Err((2, CLI_HELP.trim_end().to_owned())),
    };
    if let Err((code, error)) = result {
        let _ = writeln!(stderr, "{error}");
        return code;
    }
    0
}

fn io_failure(error: &io::Error) -> (u8, String) {
    (1, error.to_string())
}

impl fmt::Display for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded(report) => {
                write!(
                    formatter,
                    "loaded {}: record {}/{}, {} atoms, {} bonds, {} frames",
                    report.name,
                    report.record,
                    report.record_count,
                    report.atoms,
                    report.bonds,
                    report.frames
                )?;
                for diagnostic in &report.diagnostics {
                    write!(
                        formatter,
                        "\n{}:{}: {}",
                        report.name,
                        diagnostic.location().line(),
                        diagnostic.message()
                    )?;
                }
                Ok(())
            }
            Self::DeletedObject(name) => write!(formatter, "deleted object {name}"),
            Self::Edited { atoms, residues } => write!(
                formatter,
                "edited structure: {atoms} atoms, {residues} residues"
            ),
            Self::Selected(count) => write!(formatter, "selected {count} atoms"),
            Self::Count(count) => write!(formatter, "{count}"),
            Self::Colored(count) => write!(formatter, "colored {count} atoms"),
            Self::Displayed {
                representation,
                show,
                atoms,
            } => {
                write!(
                    formatter,
                    "{} {} on {atoms} atoms",
                    if *show { "showed" } else { "hid" },
                    representation.name()
                )
            }
            Self::Frame(number) => write!(formatter, "frame {number}"),
            Self::Distance(distance) => write!(formatter, "{distance:.6} Å"),
            Self::Reinitialized(scope) => write!(formatter, "reinitialized {}", scope.name()),
            Self::Fitted(count) => write!(formatter, "fitted {count} atoms"),
            Self::Projection(mode) => write!(formatter, "projection {}", mode.name()),
            Self::Png(report) => write!(
                formatter,
                "wrote {} ({} × {}, {})",
                report.path.display(),
                report.width,
                report.height,
                report.backend
            ),
        }
    }
}
