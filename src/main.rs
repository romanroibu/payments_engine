mod account;
mod cli;
mod engine;

fn main() -> anyhow::Result<()> {
    Ok(cli::run()?)
}
