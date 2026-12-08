// Sustituto de dlltool para windows-gnu cuando no hay ensamblador (`as`) en
// el sistema. Para DLL conocidas copia la librería del sysroot; para el resto
// genera una import library COFF corta directamente desde el fichero .def.
use std::env;
use std::fs;
use std::path::PathBuf;

fn put_field(dst: &mut [u8], text: &str) {
    for (i, slot) in dst.iter_mut().enumerate() {
        *slot = text.as_bytes().get(i).copied().unwrap_or(b' ');
    }
}

fn ar_header(name: &str, size: usize) -> [u8; 60] {
    let mut h = [b' '; 60];
    let nb = name.as_bytes();
    for (i, b) in nb.iter().enumerate().take(15) {
        h[i] = *b;
    }
    if !name.ends_with('/') && nb.len() < 16 {
        h[nb.len()] = b'/';
    }
    put_field(&mut h[16..28], "0");
    put_field(&mut h[28..34], "0");
    put_field(&mut h[34..40], "0");
    put_field(&mut h[40..48], "0");
    put_field(&mut h[48..58], &size.to_string());
    h[58] = b'`';
    h[59] = b'\n';
    h
}

fn push_member(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    out.extend_from_slice(&ar_header(name, data.len()));
    out.extend_from_slice(data);
    if data.len() % 2 != 0 {
        out.push(b'\n');
    }
}

fn parse_def(path: &PathBuf) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut symbols = Vec::new();
    let mut in_exports = false;
    for line in text.lines() {
        let line = line.trim();
        if line.eq_ignore_ascii_case("EXPORTS") {
            in_exports = true;
            continue;
        }
        if !in_exports || line.is_empty() || line.starts_with(';') {
            continue;
        }
        let name = line
            .split_whitespace()
            .next()
            .unwrap_or("")
            .split('=')
            .next()
            .unwrap_or("")
            .trim_matches('"');
        if !name.is_empty() {
            symbols.push(name.to_string());
        }
    }
    symbols
}

/// Ar de importación COFF de 64 bit con un objeto corto por símbolo.
fn make_import_library(symbols: &[String], dll: &str) -> Vec<u8> {
    let mut names: Vec<String> = Vec::new();
    for s in symbols {
        names.push(s.clone());
        names.push(format!("__imp_{}", s));
    }

    let symtab_len = 4 + 4 * names.len() + names.iter().map(|n| n.len() + 1).sum::<usize>();
    let mut out = b"!<arch>\n".to_vec();
    // Espacio reservado para la tabla de símbolos (se rellena al final).
    out.extend_from_slice(&ar_header("/", symtab_len));
    out.resize(8 + 60 + ((symtab_len + 1) & !1), 0);
    // Tabla de nombres largos vacía.
    push_member(&mut out, "//", b"");

    let mut offsets = Vec::with_capacity(names.len());
    let mut cursor = 8 + 60 + ((symtab_len + 1) & !1) + 60;

    for (index, symbol) in symbols.iter().enumerate() {
        offsets.push(cursor);
        offsets.push(cursor);

        let strings_len = symbol.len() + 1 + dll.len() + 1;
        let mut data = Vec::with_capacity(20 + strings_len);
        data.extend_from_slice(&0u16.to_le_bytes()); // Sig1
        data.extend_from_slice(&0xffffu16.to_le_bytes()); // Sig2
        data.extend_from_slice(&0u16.to_le_bytes()); // Version
        data.extend_from_slice(&0x8664u16.to_le_bytes()); // AMD64
        data.extend_from_slice(&0u32.to_le_bytes()); // TimeDateStamp
        data.extend_from_slice(&(strings_len as u32).to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes()); // Ordinal/Hint
        // Type = CODE (0), NameType = IMPORT_NAME (1).
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(symbol.as_bytes());
        data.push(0);
        data.extend_from_slice(dll.as_bytes());
        data.push(0);

        push_member(&mut out, &format!("imp{}", index), &data);
        cursor += 60 + ((data.len() + 1) & !1);
    }

    let symtab_start = 8 + 60;
    let mut table = Vec::with_capacity(symtab_len);
    table.extend_from_slice(&(names.len() as u32).to_be_bytes());
    for offset in &offsets {
        table.extend_from_slice(&(*offset as u32).to_be_bytes());
    }
    for name in &names {
        table.extend_from_slice(name.as_bytes());
        table.push(0);
    }
    out[symtab_start..symtab_start + symtab_len].copy_from_slice(&table);
    out
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("GNU dlltool (rust shim) 2.42");
        return;
    }

    let mut def = PathBuf::new();
    let mut dll = String::new();
    let mut out = PathBuf::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-d" => {
                def = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            "-D" => {
                dll = args.get(i + 1).cloned().unwrap_or_default();
                i += 2;
            }
            "-l" => {
                out = PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
                i += 2;
            }
            _ => i += 1,
        }
    }
    if out.as_os_str().is_empty() {
        std::process::exit(1);
    }
    if let Some(parent) = out.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let name = dll.strip_suffix(".dll").unwrap_or(&dll);
    let sysroot = env::var("DLLTOOL_SHIM_SYSROOT").unwrap_or_else(|_| {
        "C:/Users/User/.rustup/toolchains/stable-x86_64-pc-windows-gnu".to_string()
    });
    let known = PathBuf::from(sysroot)
        .join("lib/rustlib/x86_64-pc-windows-gnu/lib/self-contained")
        .join(format!("lib{}.a", name));

    let result = if known.exists() {
        fs::copy(&known, &out).map(|_| ())
    } else {
        fs::write(&out, make_import_library(&parse_def(&def), &dll))
    };

    if let Err(e) = result {
        eprintln!("dlltool shim: {}", e);
        std::process::exit(1);
    }
}
