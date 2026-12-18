//! Starts the false Gitea with the demonstration data and prints how to connect to it.

use anyhow::{Context, Result, bail};

#[tokio::main]
async fn main() -> Result<()> {
    let mut port = 3009;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                port = args.next().context("--port needs a number")?.parse().context("--port needs a number")?
            }
            _ => bail!("Unknown argument {arg}. Usage: fake-gitea [--port 3009]"),
        }
    }
    let server = fake_gitea::demo::builder().port(port).start().await?;
    println!("url    {}", server.url());
    println!("token  {}", fake_gitea::token(fake_gitea::demo::ME));
    tokio::signal::ctrl_c().await?;
    Ok(())
}
