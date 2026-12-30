//! Starts the false Jira with the demonstration data and prints how to connect to it.

use anyhow::{Context, Result, bail};

#[tokio::main]
async fn main() -> Result<()> {
    let mut port = 3010;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                port = args.next().context("--port needs a number")?.parse().context("--port needs a number")?
            }
            _ => bail!("Unknown argument {arg}. Usage: fake-jira [--port 3010]"),
        }
    }
    let server = fake_jira::demo::builder().port(port).start().await?;
    println!("url    {}", server.url());
    println!("email  {}", fake_jira::email(fake_jira::demo::ME));
    println!("token  {}", fake_jira::token(fake_jira::demo::ME));
    println!("owner  Owner");
    tokio::signal::ctrl_c().await?;
    Ok(())
}
