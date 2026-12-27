#![forbid(unsafe_code)]

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use froodi::DependencyGraph;
use std::{
    fs,
    io::{self, IsTerminal as _, Read as _, Write as _},
    path::PathBuf,
    process::ExitCode,
};

/// Visualize Froodi factory dependencies.
#[derive(Parser)]
#[command(version, propagate_version = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Draw a graph with arrows from each factory to its inputs.
    #[command(after_help = "Examples
  froodi graph < factories.json > factories.mmd
  froodi graph factories.json -f d2 | d2 - factories.png
  froodi graph factories.json --format html --output factories.html")]
    Graph {
        /// JSON snapshot from DependencyGraph::to_json(). Omit or use '-' for stdin.
        input: Option<PathBuf>,

        /// Diagram format. HTML produces a standalone page.
        #[arg(short, long, value_enum, default_value_t = Format::Mermaid)]
        format: Format,

        /// Write to a file. Omit or use '-' for stdout.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Mermaid,
    D2,
    Dot,
    Html,
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("froodi: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run() -> Result<(), String> {
    let Some(Command::Graph { input, format, output }) = Cli::parse().command else {
        return Cli::command().print_help().map_err(|error| error.to_string());
    };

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
    let diagram = match format {
        Format::Mermaid => graph.render_mermaid(),
        Format::D2 => graph.render_d2(),
        Format::Dot => graph.render_dot(),
        Format::Html => graph.render_html(),
    };
    if let Some(path) = output.filter(|path| path.as_os_str() != "-") {
        fs::write(&path, diagram).map_err(|error| format!("cannot write {}: {error}", path.display()))
    } else {
        io::stdout()
            .lock()
            .write_all(diagram.as_bytes())
            .map_err(|error| format!("cannot write stdout: {error}"))
    }
}
