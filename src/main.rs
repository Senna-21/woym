mod capture;
mod diff;
mod export;
mod plan;
mod sbom;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("diff") => {
            if diff::run(&args[1..])? {
                std::process::exit(1);
            }
            Ok(())
        }
        Some("sbom") => sbom::run(&args[1..]),
        Some("export") => export::run(&args[1..]),
        _ => capture::run(),
    }
}
