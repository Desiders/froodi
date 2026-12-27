#![forbid(unsafe_code)]

use froodi::DependencyGraph;
use std::{
    env, fs,
    io::{self, IsTerminal as _, Read as _, Write as _},
    path::PathBuf,
    process::ExitCode,
};

const HELP: &str = "\
Draw a Froodi factory dependency graph.

Usage
  froodi graph [OPTIONS] [INPUT]

INPUT is a JSON snapshot produced by DependencyGraph::to_json().
Omit INPUT or use '-' to read from stdin.
Arrows point from each factory to the types it depends on.

Options
  -f, --format FORMAT   mermaid (default), d2, dot, or html (standalone)
  -o, --output FILE     Write to FILE instead of stdout
  -h, --help            Print this help
  -V, --version         Print the version

Examples
  froodi graph < factories.json > factories.mmd
  froodi graph factories.json --format html --output factories.html
";

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("froodi: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let mut graph_command = false;
    let mut input = None;
    let mut output = None;
    let mut render: fn(&DependencyGraph) -> String = DependencyGraph::render_mermaid;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                print!("{HELP}");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("froodi {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("graph") if !graph_command => graph_command = true,
            _ if !graph_command => return Err(format!("unknown command {arg:?}, see --help")),
            Some("-f" | "--format") => {
                let value = args.next().ok_or("--format requires mermaid, d2, dot, or html")?;
                render = match value.to_str() {
                    Some("mermaid") => DependencyGraph::render_mermaid,
                    Some("d2") => DependencyGraph::render_d2,
                    Some("dot") => DependencyGraph::render_dot,
                    Some("html") => DependencyGraph::render_html,
                    _ => return Err(format!("unknown format {value:?}, expected mermaid, d2, dot, or html")),
                };
            }
            Some("-o" | "--output") => output = Some(PathBuf::from(args.next().ok_or("--output requires a file name")?)),
            Some(value) if value.starts_with('-') && value != "-" => return Err(format!("unknown option {value}, see --help")),
            _ if input.is_some() => return Err(format!("unexpected argument {arg:?}, see --help")),
            _ => input = Some(PathBuf::from(arg)),
        }
    }

    if !graph_command {
        print!("{HELP}");
        return Ok(());
    }

    let json = if let Some(path) = input.filter(|path| path.as_os_str() != "-") {
        fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?
    } else {
        if io::stdin().is_terminal() {
            return Err("supply a graph JSON file or pipe a snapshot to stdin, see --help".into());
        }
        let mut json = String::new();
        io::stdin()
            .read_to_string(&mut json)
            .map_err(|error| format!("cannot read stdin: {error}"))?;
        json
    };
    let graph = DependencyGraph::from_json(&json).map_err(|error| format!("invalid graph JSON: {error}"))?;
    let diagram = render(&graph);
    if let Some(path) = output.filter(|path| path.as_os_str() != "-") {
        fs::write(&path, diagram).map_err(|error| format!("cannot write {}: {error}", path.display()))
    } else {
        io::stdout()
            .lock()
            .write_all(diagram.as_bytes())
            .map_err(|error| format!("cannot write stdout: {error}"))
    }
}
