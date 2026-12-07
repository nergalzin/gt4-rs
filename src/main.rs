use gt4rs::adc::Script;
use gt4rs::disc::Disc;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: gt4rs <command> <disc.iso> [args]

  info     <disc>                      what the disc is
  ls       <disc> [prefix]             the files whose path starts with prefix
  extract  <disc> <path> <out>         one file, unpacked, to out (a file); a prefix ending in / to a folder
  adc      <disc> [path]               a script's listing; without a path, every script read and counted
  program  <disc>                      the game program's place and size";

fn run(args: &[String]) -> gt4rs::Result<()> {
    let (cmd, disc_path) = match (args.first(), args.get(1)) {
        (Some(c), Some(d)) => (c.as_str(), d),
        _ => {
            println!("{USAGE}");
            return Ok(());
        }
    };
    let disc = Disc::open(disc_path)?;
    match cmd {
        "info" => {
            println!("serial   {}  version {}  video {}", disc.info.serial, disc.info.version, disc.info.video);
            println!("volume   {}", disc.info.volume_id);
            for v in &disc.volumes {
                let packed = v.files.iter().filter(|f| f.packed).count();
                println!("{:<9}{} files ({} packed), index {} bytes", v.name, v.files.len(), packed, v.index_size);
            }
            println!("total    {} files", disc.file_count());
            if disc.info.is_online_beta_based() {
                println!("built on the Online Public Beta's disc (SCUS-97436): the boot ELF is the program");
            }
        }
        "ls" => {
            let prefix = args.get(2).map(String::as_str).unwrap_or("");
            for p in disc.paths().into_iter().filter(|p| p.starts_with(prefix)) {
                let f = disc.file(p).unwrap();
                println!("{:>10}  {}{}", f.size, p, if f.packed { "  (packed)" } else { "" });
            }
        }
        "extract" => {
            let (path, out) = match (args.get(2), args.get(3)) {
                (Some(p), Some(o)) => (p, PathBuf::from(o)),
                _ => {
                    println!("{USAGE}");
                    return Ok(());
                }
            };
            if path.ends_with('/') {
                let mut n = 0;
                for p in disc.paths().into_iter().filter(|p| p.starts_with(path.as_str())) {
                    let to = out.join(p);
                    if let Some(d) = to.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    std::fs::write(to, disc.read(p)?)?;
                    n += 1;
                }
                println!("{n} files written to {}", out.display());
            } else {
                std::fs::write(&out, disc.read(path)?)?;
            }
        }
        "adc" => match args.get(2) {
            Some(path) => print!("{}", Script::parse(&disc.read(path)?)?.code.disassemble(0)),
            None => {
                let (mut read, mut instructions, mut functions) = (0usize, 0usize, 0usize);
                let mut other: std::collections::BTreeMap<u32, usize> = Default::default();
                let mut failed = 0usize;
                for p in disc.paths().into_iter().filter(|p| p.ends_with(".adc")) {
                    let data = disc.read(p)?;
                    let v = Script::version_of(&data);
                    if !Script::readable(v) {
                        *other.entry(v).or_default() += 1;
                        continue;
                    }
                    match Script::parse(&data) {
                        Ok(s) => {
                            let (i, f) = s.code.totals();
                            read += 1;
                            instructions += i;
                            functions += f;
                        }
                        Err(e) => {
                            failed += 1;
                            println!("{p}: {e}");
                        }
                    }
                }
                println!("{read} scripts read: {instructions} instructions, {functions} functions ({failed} failed)");
                for (v, n) in other {
                    println!("  {n} of version {v} (not read)");
                }
            }
        },
        "program" => {
            let img = disc.program()?;
            println!("load 0x{:08X}, entry 0x{:08X}, {} bytes", img.load_address, img.entry, img.bytes.len());
        }
        _ => println!("{USAGE}"),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
