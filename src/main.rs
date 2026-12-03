// SPDX-License-Identifier: GPL-3.0-only
mod log;
mod matrix;
mod printer;
mod render;
mod usb;
mod web;
use anyhow::{anyhow, ensure, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io::Read, path::PathBuf};
#[derive(Parser)]
#[command(version, about = "DRUCKWERK / label printing automation")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Command,
}
#[derive(Args)]
struct Compose {
    template: String,
    #[arg(long)]
    tape: Option<f64>,
    #[arg(long)]
    length: Option<f64>,
    #[arg(long = "set", value_name = "FIELD=VALUE")]
    sets: Vec<String>,
    #[arg(long)]
    data: Option<String>,
}
impl Compose {
    fn job(self) -> Result<render::Job> {
        let mut fields: BTreeMap<String, String> = match self.data {
            Some(d) => {
                let mut s = String::new();
                if d == "-" {
                    std::io::stdin().read_to_string(&mut s)?;
                } else {
                    s = fs::read_to_string(d)?;
                }
                serde_json::from_str(&s)?
            }
            None => BTreeMap::new(),
        };
        for s in self.sets {
            let (k, v) = s
                .split_once('=')
                .ok_or_else(|| anyhow!("--set expects FIELD=VALUE"))?;
            fields.insert(k.to_owned(), v.to_owned());
        }
        Ok(render::Job {
            template: self.template,
            tape: self.tape,
            length: self.length,
            fields,
        })
    }
}
#[derive(Subcommand)]
enum Command {
    Printers,
    Tapes,
    Templates,
    Template {
        name: String,
    },
    Status {
        #[arg(long)]
        initialize: bool,
    },
    Render {
        #[command(flatten)]
        compose: Compose,
        #[arg(short, long)]
        output: PathBuf,
    },
    Print {
        #[command(flatten)]
        compose: Compose,
        #[arg(long, default_value_t = 1)]
        copies: u8,
        #[arg(long, value_enum, default_value = "cut")]
        cut: usb::CutMode,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
    },
    Serve {
        #[arg(long, default_value_t = 8765)]
        port: u16,
    },
}
fn run(cmd: Command) -> Result<Option<Value>> {
    let v = match cmd {
        Command::Printers => usb::discover()?,
        Command::Tapes => json!(render::TAPES
            .iter()
            .map(|t| json!({"mm":t.0,"driver_dots":t.1,"safe_dots":t.2}))
            .collect::<Vec<_>>()),
        Command::Templates => json!(render::templates()?.into_values().collect::<Vec<_>>()),
        Command::Template { name } => json!(render::templates()?
            .get(&name)
            .ok_or_else(|| anyhow!("Unknown template {name}"))?),
        Command::Status { initialize } => usb::status(initialize)?,
        Command::Render { compose, output } => {
            let (a, mut m) = render::render(&compose.job()?)?;
            fs::write(&output, a.png()?)?;
            m["file"] = json!(output);
            m
        }
        Command::Print {
            compose,
            copies,
            cut,
            dry_run,
            yes,
        } => {
            ensure!((1..=20).contains(&copies), "Copies must be 1-20");
            ensure!(
                yes || dry_run,
                "Physical print requires --yes; use --dry-run to validate"
            );
            let (a, mut m) = render::render(&compose.job()?)?;
            if dry_run {
                m["status"] = json!("dry-run");
                m["copies"] = json!(copies);
                m["cut_mode"] = json!(cut);
                m["cut_plan"] = usb::cut_plan(cut, copies)?;
                m
            } else {
                usb::print(&a, m, copies, cut)?
            }
        }
        Command::Serve { port } => {
            web::serve(port)?;
            return Ok(None);
        }
    };
    Ok(Some(v))
}
fn main() {
    let cli = Cli::parse();
    match run(cli.cmd) {
        Ok(Some(v)) => println!("{}", serde_json::to_string_pretty(&v).expect("JSON")),
        Ok(None) => {}
        Err(e) => {
            if cli.json {
                eprintln!("{}", json!({"error":format!("{e:#}")}));
            } else {
                eprintln!("ERROR: {e:#}");
            }
            std::process::exit(2);
        }
    }
}
