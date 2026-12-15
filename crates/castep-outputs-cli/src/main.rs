//! `castep-outputs <file>` — parse a CASTEP file and print JSON to stdout.

use std::io::Write;
use std::process::ExitCode;

use castep_outputs::{parse_format_bytes, CastepFilters, FileFormat, ParseOptions};

const USAGE: &str = "\
Usage: castep-outputs [OPTIONS] <FILE>

Parse a CASTEP output file and print `{ \"data\": ..., \"warnings\": [...] }` as JSON.

Options:
  -f, --format <EXT>     Force a format (e.g. castep, bands, phonon_dos) instead of
                         detecting it from the file extension
      --strict           Treat warnings as errors
      --filters <NAMES>  .castep sections to extract, e.g. HIGH or \"CELL|POSITION\"
      --compact          Print compact rather than pretty JSON
  -h, --help             Print this help
";

struct Args {
    file: String,
    format: Option<String>,
    strict: bool,
    filters: Option<String>,
    compact: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut file = None;
    let mut format = None;
    let mut strict = false;
    let mut filters = None;
    let mut compact = false;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" => return Ok(None),
            "--strict" => strict = true,
            "--compact" => compact = true,
            "-f" | "--format" => format = Some(it.next().ok_or("--format needs a value")?),
            "--filters" => filters = Some(it.next().ok_or("--filters needs a value")?),
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}")),
            _ => {
                if file.replace(a).is_some() {
                    return Err("only one input file may be given".into());
                }
            }
        }
    }
    let file = file.ok_or("missing input file")?;
    Ok(Some(Args {
        file,
        format,
        strict,
        filters,
        compact,
    }))
}

fn run(args: Args) -> Result<(), String> {
    let format = match &args.format {
        Some(ext) => FileFormat::from_extension(ext.trim_start_matches('.'))
            .ok_or_else(|| format!("unknown format {ext:?}"))?,
        None => FileFormat::from_filename(&args.file)
            .ok_or_else(|| format!("cannot detect format of {:?}; use --format", args.file))?,
    };
    let filters = match &args.filters {
        Some(s) => {
            Some(CastepFilters::from_names(s).ok_or_else(|| format!("bad --filters {s:?}"))?)
        }
        None => None,
    };
    let options = ParseOptions {
        strict: args.strict,
        filters,
    };
    let bytes = std::fs::read(&args.file).map_err(|e| format!("{}: {e}", args.file))?;
    let out = parse_format_bytes(format, &bytes, &options).map_err(|e| e.to_string())?;
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let res = if args.compact {
        serde_json::to_writer(&mut lock, &out)
    } else {
        serde_json::to_writer_pretty(&mut lock, &out)
    };
    res.map_err(|e| e.to_string())?;
    writeln!(lock).map_err(|e| e.to_string())?;
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(None) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Some(args)) => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}
