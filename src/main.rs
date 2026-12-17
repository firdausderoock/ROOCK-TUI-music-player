fn main() -> anyhow::Result<()> {
    roock::app::run(<roock::cli::Cli as clap::Parser>::parse())
}
