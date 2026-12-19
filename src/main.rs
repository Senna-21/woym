mod capture;
mod plan;

#[cfg(test)]
mod tests;

fn main() -> anyhow::Result<()> {
    capture::run()
}
