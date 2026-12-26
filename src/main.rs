mod cli_language;

use cli_language::Language;
use rarust::{
    Format, Progress, ProgressEvent, Selection, Stage, Summary, create_progress,
    extract_selected_progress, list, test_progress,
};
use std::{
    env,
    io::{self, Read, Write},
    path::PathBuf,
    process::ExitCode,
};

fn send_progress(event: &ProgressEvent) {
    let phase = match event.stage {
        Stage::Scan => "scan",
        Stage::Work => "work",
        Stage::Done => "done",
    };
    // Names rechaza caracteres de control, incluidas tabulaciones y saltos.
    // Un receptor cerrado no debe interrumpir la escritura de un RAR.
    let _ = writeln!(
        io::stderr().lock(),
        "RARUST\t{phase}\t{}\t{}\t{}\t{}\t{}",
        event.done,
        event.total,
        event.index,
        event.files,
        event.name
    );
}

// La aplicación puede marcar hasta 100 000 entradas. Recibir la lista por
// stdin evita el límite de argumentos y conserva espacios y caracteres Unicode.
fn read_selection() -> io::Result<Vec<String>> {
    const MAX: usize = 32 * 1024 * 1024 + 100_000;
    let mut text = String::new();
    io::stdin()
        .lock()
        .take((MAX + 1) as u64)
        .read_to_string(&mut text)?;
    if text.len() > MAX || text.lines().take(100_001).count() > 100_000 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Selección demasiado grande",
        ));
    }
    Ok(text.lines().map(str::to_owned).collect())
}

fn run(language: Language) -> io::Result<()> {
    let help = language.help();
    let report = |command: char, stats: Summary| {
        if env::var_os("RARUST_BILINGUAL_SUMMARY").is_some() {
            println!(
                "{}\t{}",
                Language::Spanish.summary(command, stats.clone()),
                Language::English.summary(command, stats)
            );
        } else {
            println!("{}", language.summary(command, stats));
        }
    };
    let mut args = env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    let paths = args.map(PathBuf::from).collect::<Vec<_>>();
    let mut paths = paths.as_slice();
    let mut format = Format::Rar5;
    let mut threads = 0;
    let mut show_progress = false;
    let mut includes = Vec::new();
    let mut stdin_selection = false;
    let extracting = matches!(command.to_str(), Some("x" | "extraer"));
    let usage = || io::Error::new(io::ErrorKind::InvalidInput, help);
    while let Some((key, rest)) = paths.split_first() {
        match key.to_str() {
            Some("--include") if extracting && !stdin_selection => {
                let name = rest.first().and_then(|n| n.to_str()).ok_or_else(usage)?;
                includes.push(name.to_owned());
            }
            Some("--selection-stdin") if extracting && !stdin_selection && includes.is_empty() => {
                stdin_selection = true;
                paths = rest;
                continue;
            }
            Some("--format") if matches!(command.to_str(), Some("c" | "crear")) => {
                format = match rest.first().and_then(|s| s.to_str()) {
                    Some("3" | "4") => Format::Classic,
                    Some("5") => Format::Rar5,
                    Some("7") => Format::Rar7,
                    _ => return Err(usage()),
                };
            }
            Some("--progress")
                if matches!(
                    command.to_str(),
                    Some("c" | "crear" | "t" | "verificar" | "x" | "extraer")
                ) =>
            {
                show_progress = true;
                paths = rest;
                continue;
            }
            Some("--threads")
                if matches!(
                    command.to_str(),
                    Some("c" | "crear" | "x" | "extraer" | "t" | "verificar")
                ) =>
            {
                threads = rest
                    .first()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or_else(usage)?;
            }
            Some("--") => {
                paths = rest;
                break;
            }
            Some(s) if s.starts_with("--") => return Err(usage()),
            _ => break,
        }
        paths = &rest[1..];
    }
    let mut send = send_progress;
    let mut progress = if show_progress {
        Progress::new(&mut send)
    } else {
        Progress::default()
    };
    match (command.to_str(), paths) {
        (Some("" | "-h" | "--help" | "ayuda"), []) => println!("{help}"),
        (Some("--version" | "-V"), []) => println!("RARust {}", env!("CARGO_PKG_VERSION")),
        (Some("c" | "crear"), [archive, inputs @ ..]) => report(
            'c',
            create_progress(archive, inputs, format, threads, &mut progress)?,
        ),
        (Some("l" | "listar"), [archive]) => {
            let attributes = env::var_os("RARUST_LIST_ATTRIBUTES").is_some();
            let mut out = io::BufWriter::new(io::stdout().lock());
            for entry in list(archive)? {
                let kind = if entry.link.is_some() {
                    "enlace"
                } else if entry.directory {
                    "carpeta"
                } else {
                    "archivo"
                };
                write!(
                    out,
                    "{kind}\t{}\t{}\t{}",
                    entry.size, entry.packed, entry.name
                )?;
                if attributes {
                    write!(out, "\t{}", u8::from(entry.hidden))?;
                }
                writeln!(out)?;
            }
            out.flush()?;
        }
        (Some("t" | "verificar"), [archive]) => {
            report('t', test_progress(archive, threads, &mut progress)?)
        }
        (Some("x" | "extraer"), [archive, dest, rest @ ..]) if rest.len() <= 1 => {
            let limit = match rest.first() {
                None => 64 << 30,
                Some(value) => value
                    .to_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .and_then(|n| n.checked_mul(1 << 20))
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidInput, language.limit_error())
                    })?,
            };
            let exact;
            let selection = if stdin_selection {
                exact = read_selection()?;
                Selection::Exact(&exact)
            } else if includes.is_empty() {
                Selection::All
            } else {
                Selection::Include(&includes)
            };
            report(
                'x',
                extract_selected_progress(archive, dest, limit, threads, selection, &mut progress)?,
            );
        }
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, help)),
    }
    Ok(())
}

fn main() -> ExitCode {
    let language = if env::var("RARUST_LANG").as_deref() == Ok("en") {
        Language::English
    } else {
        Language::Spanish
    };
    if let Err(error) = run(language) {
        eprintln!("Error: {}", language.diagnostic(&error));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
