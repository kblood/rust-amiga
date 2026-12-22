use std::process::ExitCode;

fn main() -> ExitCode {
    let mut opts = ir2c::Options::default();
    let (mut input, mut output) = (None, None);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" => output = args.next(),
            "--header" => {
                let f = args.next().unwrap_or_default();
                match std::fs::read_to_string(&f) {
                    Ok(t) => opts.header = t,
                    Err(e) => {
                        eprintln!("ir2c: {f}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--max-stack-align" => opts.max_stack_align = args.next().and_then(|n| n.parse().ok()).unwrap_or(0),
            _ if a.starts_with('-') => {
                eprintln!("usage: ir2c input.ll -o output.c [--header file.h] [--max-stack-align n]");
                return ExitCode::FAILURE;
            }
            _ => input = Some(a),
        }
    }
    let (Some(input), Some(output)) = (input, output) else {
        eprintln!("usage: ir2c input.ll -o output.c [--header file.h] [--max-stack-align n]");
        return ExitCode::FAILURE;
    };
    let run = || -> Result<(), String> {
        let ir = std::fs::read_to_string(&input).map_err(|e| format!("{input}: {e}"))?;
        let c = ir2c::translate(&ir, &opts)?;
        std::fs::write(&output, c).map_err(|e| format!("{output}: {e}"))
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ir2c: {e}");
            ExitCode::FAILURE
        }
    }
}
