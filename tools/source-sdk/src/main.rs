use manga_source::{Access, Request, Source};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(usage_rs::Cli)]
#[usage(
    bin = "manga-source",
    version,
    about = "Test Tyle manga sources. Offline by default.",
    arg_required_else_help = true
)]
struct Cli {
    /// Grant HTTPS GET access to a declared domain (comma-separated). Never used by test.
    #[usage(long, global = true)]
    allow_host: Option<String>,
    #[usage(subcommand)]
    command: Command,
}

#[derive(usage_rs::Subcommands)]
enum Command {
    /// Create a new directory with a working plugin and offline tests.
    Init { dir: PathBuf },
    /// Compile the plugin and check all entry points without executing them.
    Check { dir: PathBuf },
    /// Compare every offline case with its expected JSON.
    Test { dir: PathBuf },
    /// Search a one-based results page.
    Search {
        dir: PathBuf,
        query: String,
        #[usage(long)]
        page: Option<i64>,
    },
    /// Read gallery metadata by gallery ID.
    Detail { dir: PathBuf, id: String },
    /// List chapters by gallery ID.
    Chapters { dir: PathBuf, id: String },
    /// Resolve ordered image URLs by chapter ID.
    Pages { dir: PathBuf, id: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    request: Request,
    expect: Value,
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn init(dir: &Path) -> Result<()> {
    fs::create_dir(dir)?;
    for (name, content) in [
        ("plugin.toml", include_str!("../examples/demo/plugin.toml")),
        ("main.tyl", include_str!("../examples/demo/main.tyl")),
        (
            "fixtures.json",
            include_str!("../examples/demo/fixtures.json"),
        ),
        ("cases.json", include_str!("../examples/demo/cases.json")),
    ] {
        fs::write(dir.join(name), content)?;
    }
    Ok(())
}

async fn test(dir: &Path) -> Result<Value> {
    let plugin = Source::load(dir, Access::fixtures(&dir.join("fixtures.json"))?)?;
    let cases: Vec<Case> = serde_json::from_slice(&fs::read(dir.join("cases.json"))?)?;
    if cases.is_empty() {
        return Err("no test cases".into());
    }
    let mut failed = 0;
    let count = cases.len();
    for (i, case) in cases.into_iter().enumerate() {
        eprintln!("case {} {:?}", i + 1, case.request);
        let actual = match plugin.run(case.request).await {
            Ok(result) => serde_json::to_value(result)?,
            Err(e) => {
                eprintln!("case {}: {e}", i + 1);
                failed += 1;
                continue;
            }
        };
        if actual != case.expect {
            failed += 1;
            eprintln!(
                "case {}: expected {} but got {}",
                i + 1,
                case.expect,
                actual
            );
        }
    }
    if failed != 0 {
        return Err(format!("{failed}/{count} failed").into());
    }
    Ok(json!({"plugin":plugin.manifest().id,"passed":count}))
}

async fn run(cli: Cli) -> Result<Value> {
    use Command::*;
    let (dir, request) = match cli.command {
        Init { dir } => {
            init(&dir)?;
            return Ok(json!({"created":dir}));
        }
        Check { dir } => {
            return Ok(serde_json::to_value(
                Source::load(&dir, Access::Offline)?.manifest(),
            )?);
        }
        Test { dir } => return test(&dir).await,
        Search { dir, query, page } => (
            dir,
            Request::Search {
                query,
                page: page.unwrap_or(1),
            },
        ),
        Detail { dir, id } => (dir, Request::Detail { id }),
        Chapters { dir, id } => (dir, Request::Chapters { id }),
        Pages { dir, id } => (dir, Request::Pages { id }),
    };
    let access = match cli.allow_host {
        Some(hosts) => Access::Https(hosts.split(',').map(String::from).collect()),
        None => Access::fixtures(&dir.join("fixtures.json"))?,
    };
    let plugin = Source::load(&dir, access)?;
    Ok(serde_json::to_value(plugin.run(request).await?)?)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(value) => {
            println!("{value}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("manga-source: {e}");
            ExitCode::FAILURE
        }
    }
}
