//! Offline, bounded utilities. Inputs are never executed or fetched.
use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};
use url::form_urlencoded;

pub const MAX_INPUT: usize = 2048;
#[derive(Clone, Copy, Serialize)]
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub example: &'static str,
}
pub const TOOLS: &[Tool] = &[
    Tool { id: "calculate", name: "Calculator", example: "(45+18)*2" },
    Tool { id: "convert", name: "Unit converter", example: "100 cm to m" },
    Tool { id: "text", name: "Text statistics", example: "Open source is for everyone." },
    Tool { id: "sha256", name: "SHA-256 text fingerprint", example: "hello" },
    Tool { id: "json", name: "JSON formatter", example: "{\"open\":true}" },
    Tool { id: "url-encode", name: "URL component encoder", example: "Tamil & Rust" },
    Tool { id: "url-decode", name: "URL component decoder", example: "Tamil%20%26%20Rust" },
    Tool { id: "base", name: "Integer base converter", example: "FF 16 2" },
    Tool { id: "color", name: "Color code converter", example: "#226D54" },
    Tool { id: "days", name: "Calendar day difference", example: "2024-02-28 2024-03-01" },
];

#[derive(Debug, Serialize)]
pub struct ToolOutput {
    pub tool: &'static str,
    pub output: String,
}

fn day_number(s: &str) -> Option<i64> {
    if s.len() != 10 || !s.is_ascii() || &s[4..5] != "-" || &s[7..8] != "-" {
        return None;
    }
    let y: i64 = s[..4].parse().ok()?;
    let m: usize = s[5..7].parse().ok()?;
    let d: i64 = s[8..].parse().ok()?;
    if !s.bytes().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit()) || !(1..=9999).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let months = [31, if leap {29} else {28}, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=months[m-1]).contains(&d) { return None; }
    let previous = y - 1;
    Some(365 * previous + previous/4 - previous/100 + previous/400 + months[..m-1].iter().sum::<i64>() + d)
}

fn base_convert(input: &str) -> Result<String> {
    let parts: Vec<_> = input.split_whitespace().collect();
    ensure!(parts.len() == 3, "Use NUMBER FROM_BASE TO_BASE");
    let from: u32 = parts[1].parse()?;
    let to: u32 = parts[2].parse()?;
    ensure!((2..=36).contains(&from) && (2..=36).contains(&to), "Bases must be 2..36");
    let mut n = u128::from_str_radix(parts[0], from).context("Invalid unsigned integer or value exceeds 128 bits")?;
    let mut digits = Vec::new();
    loop {
        digits.push(char::from_digit((n % u128::from(to)) as u32, to).unwrap());
        n /= u128::from(to);
        if n == 0 { break; }
    }
    Ok(digits.into_iter().rev().collect::<String>().to_ascii_uppercase())
}

fn decode_component(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            ensure!(i+2 < bytes.len(), "Incomplete percent escape");
            let high = (bytes[i+1] as char).to_digit(16).context("Invalid percent escape")?;
            let low = (bytes[i+2] as char).to_digit(16).context("Invalid percent escape")?;
            output.push((high * 16 + low) as u8);
            i += 3;
        } else {
            output.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(output).context("Decoded content is not UTF-8")
}

pub fn run(id: &str, input: &str) -> Result<ToolOutput> {
    ensure!(input.len() <= MAX_INPUT, "Input must be at most {MAX_INPUT} UTF-8 bytes");
    let tool = TOOLS.iter().find(|t| t.id == id).context("Unknown tool")?;
    let output = match id {
        "calculate" | "convert" => {
            let answer = crate::instant::answer(input).context("Unsupported calculation or conversion")?;
            ensure!((id == "calculate" && answer.kind == "calculator") || (id == "convert" && answer.kind == "conversion"), "Use the matching calculator or converter");
            answer.value
        }
        "text" => format!("Bytes: {}\nUnicode scalar values: {}\nWords (whitespace-separated): {}\nLines: {}", input.len(), input.chars().count(), input.split_whitespace().count(), input.lines().count()),
        "sha256" => format!("{:x}", Sha256::digest(input.as_bytes())),
        "json" => {
            let value: serde_json::Value = serde_json::from_str(input).context("Invalid JSON")?;
            let result = serde_json::to_string_pretty(&value)?;
            ensure!(result.len() <= 32768, "Formatted JSON exceeds output budget");
            result
        }
        "url-encode" => form_urlencoded::byte_serialize(input.as_bytes()).collect::<String>().replace('+', "%20"),
        "url-decode" => decode_component(input)?,
        "base" => base_convert(input)?,
        "color" => {
            let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
            ensure!(hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()), "Use six hexadecimal RGB digits");
            let n = u32::from_str_radix(hex, 16)?;
            format!("#{}\nrgb({}, {}, {})", hex.to_ascii_uppercase(), (n >> 16) & 255, (n >> 8) & 255, n & 255)
        }
        "days" => {
            let mut words = input.split_whitespace();
            let start = words.next().and_then(day_number).context("Invalid start date")?;
            let end = words.next().and_then(day_number).context("Invalid end date")?;
            ensure!(words.next().is_none(), "Use two YYYY-MM-DD dates");
            format!("{} days (end minus start)", end - start)
        }
        _ => bail!("Unknown tool"),
    };
    Ok(ToolOutput { tool: tool.id, output })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utility_results_and_bounds() -> Result<()> {
        assert_eq!(run("base","FF 16 2")?.output,"11111111");
        assert_eq!(run("days","2024-02-28 2024-03-01")?.output,"2 days (end minus start)");
        assert!(run("days","1900-02-29 1900-03-01").is_err());
        assert_eq!(run("sha256","hello")?.output,"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        assert_eq!(run("color","#226D54")?.output,"#226D54\nrgb(34, 109, 84)");
        let s = "A + தமிழ் 😀";
        assert_eq!(run("url-decode",&run("url-encode",s)?.output)?.output,s);
        assert!(run("url-decode","%FF").is_err());
        assert!(run("url-decode","%G1").is_err());
        assert!(run("base","1 1 2").is_err());
        assert!(run("calculate",&"0".repeat(MAX_INPUT+1)).is_err());
        assert_eq!(run("json","{\"ok\":true}")?.output,"{\n  \"ok\": true\n}");
        assert!(run("text","é")?.output.contains("Bytes: 2"));
        Ok(())
    }
}
