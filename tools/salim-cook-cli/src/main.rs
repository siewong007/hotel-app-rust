mod ktx2;
mod splats;
mod sscn;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "salim-cook-cli", about = "Salim Inn Rust asset cook CLI")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Split monolithic textures-{bc7,astc}.pack into exterior/interior/rooms packs.
    SplitKtx2 {
        #[arg(long, default_value = "hotel-web-fe/public/salim-inn/cooked")]
        cooked_dir: PathBuf,
        #[arg(long)]
        recompress_zstd: bool,
    },
    /// Sample exterior.bin + interior.bin into salim-world.spz in parallel.
    BakeSplats {
        #[arg(long, default_value = "hotel-web-fe/public/salim-inn/cooked")]
        cooked_dir: PathBuf,
        #[arg(long, default_value = "hotel-web-fe/public/salim-inn/splats")]
        out_dir: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Command::SplitKtx2 {
            cooked_dir,
            recompress_zstd,
        } => ktx2::split_ktx2_packs(&cooked_dir, recompress_zstd),
        Command::BakeSplats {
            cooked_dir,
            out_dir,
        } => splats::bake_splats(&cooked_dir, &out_dir),
    }
}
