//! Lobotoshop — лёгкий растровый редактор, управляемый пачками текстовых команд.
mod exec;
mod fx;
mod gui;
mod icons;
mod model;
mod script;

const HELP: &str = "Lobotoshop\n  lobotoshop                    запустить редактор\n  lobotoshop script.lbs         запустить и выполнить скрипт\n  lobotoshop --run script.lbs [--keep-going]   выполнить без окна (экспорт командой export)\n  lobotoshop --help";

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let read = |p: &str| {
        std::fs::read_to_string(p).unwrap_or_else(|e| {
            eprintln!("не удалось прочитать скрипт '{p}': {e}");
            std::process::exit(2)
        })
    };
    if let Some(p) = args.iter().position(|a| a == "--run") {
        let src = read(args.get(p + 1).map_or_else(
            || {
                eprintln!("{HELP}");
                std::process::exit(2)
            },
            |s| s.as_str(),
        ));
        let mut doc = model::Doc::new();
        let rep = doc.run(&src, args.iter().any(|a| a == "--keep-going"));
        for (err, l) in &rep.log {
            println!("{}{l}", if *err { "ERR " } else { "ok  " });
        }
        std::process::exit((rep.errors > 0) as i32);
    }
    let script = args
        .first()
        .filter(|a| !a.starts_with('-'))
        .map(|p| read(p));
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Lobotoshop")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Lobotoshop",
        opts,
        Box::new(|cc| Ok(Box::new(gui::App::new(cc, script)))),
    )
}
