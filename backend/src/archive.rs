//! Stream both outer and nested archives to an abstract object upload. Only
//! XLSX worksheet scratch files need temporary seekable storage.
use crate::{
    App,
    answers::escape,
    export,
    process::Row,
    spec::{Kind, Plan, Table},
    storage::Upload,
    submit::Attachment,
};
use anyhow::{Result, ensure};
use axum::body::Bytes;
use rust_xlsxwriter::{Color, Format, Workbook};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
    io::{self, BufWriter, Read, Seek, Write},
};
use tokio::runtime::Handle;
use tokio_util::io::SyncIoBridge;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

pub struct Package {
    pub plan: Plan,
    pub rows: Vec<Row>,
    pub report: String,
    pub summary: Option<String>,
}
struct Sink<'a> {
    upload: &'a mut dyn Upload,
    size: u64,
}
impl Write for Sink<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Handle::current().block_on(self.upload.write(Bytes::copy_from_slice(buf)))?;
        self.size += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn clean(s: &str) -> String {
    let mut t=s.chars().map(|c|if c.is_control()||matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){'_'}else{c}).collect::<String>();
    t = t.trim_matches([' ', '.']).to_owned();
    if t.is_empty() {
        return "未填写".into();
    }
    if t.len() > 180 {
        let suffix = t
            .rsplit_once('.')
            .filter(|(_, e)| e.len() <= 20)
            .map(|(_, e)| format!(".{e}"))
            .unwrap_or_default();
        t.truncate(t.floor_char_boundary(154));
        t.push_str(&suffix);
    }
    let stem = t.split('.').next().unwrap().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "AUX" | "NUL" | "PRN")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4)
    {
        t.insert(0, '_')
    }
    t
}
fn expand(t: &str, row: &Row, file: Option<&Attachment>) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let (k, tail) = after.split_once('}').expect("compiled path");
        let value = if let Some(f) = file {
            let (stem, ext) = f.name.rsplit_once('.').unwrap_or((&f.name, ""));
            match k {
                "原名" => f.name.clone(),
                "文件名" => stem.to_owned(),
                "扩展名" => ext.to_owned(),
                "字段" => f.field.clone(),
                _ => row.value(k),
            }
        } else {
            row.value(k)
        };
        if k == "扩展名" && value.is_empty() {
            if out.ends_with('.') {
                out.pop();
            }
        } else {
            out.push_str(&clean(&value))
        }
        rest = tail;
    }
    out.push_str(rest);
    out.split('/').map(clean).collect::<Vec<_>>().join("/")
}
#[derive(Default)]
struct Names {
    files: HashSet<String>,
    dirs: HashSet<String>,
    next: BTreeMap<String, u32>,
}
impl Names {
    fn allocate(&mut self, raw: &str) -> String {
        let mut path = String::new();
        let mut parts = raw.split('/').map(clean).peekable();
        while let Some(part) = parts.next() {
            let folder = parts.peek().is_some();
            let base = format!("{path}{part}");
            let mut candidate = base.clone();
            while self.files.contains(&candidate.to_lowercase())
                || (!folder && self.dirs.contains(&candidate.to_lowercase()))
            {
                let n = self.next.entry(base.to_lowercase()).or_insert(1);
                *n += 1;
                candidate = if !folder && let Some((stem, ext)) = part.rsplit_once('.') {
                    format!("{path}{stem} ({n}).{ext}")
                } else {
                    format!("{base} ({n})")
                };
            }
            if folder {
                self.dirs.insert(candidate.to_lowercase());
                path = candidate + "/"
            } else {
                self.files.insert(candidate.to_lowercase());
                return candidate;
            }
        }
        unreachable!()
    }
}
fn start<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    names: &mut Names,
    path: &str,
    compress: bool,
) -> Result<String> {
    let name = names.allocate(path);
    let method = if compress {
        CompressionMethod::Deflated
    } else {
        CompressionMethod::Stored
    };
    zip.start_file(
        &name,
        SimpleFileOptions::default()
            .compression_method(method)
            .unix_permissions(0o644),
    )?;
    Ok(name)
}
fn csv_cell(s: &str) -> String {
    let protect = if s
        .trim_start()
        .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || s.starts_with(['\r', '\n', '\t'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{protect}{}\"", s.replace('"', "\"\""))
}
fn table<W: Write + Seek>(zip: &mut ZipWriter<W>, spec: &Table, rows: &[Row]) -> Result<()> {
    if spec.path.ends_with(".csv") {
        zip.write_all(&[0xef, 0xbb, 0xbf])?;
        let line = |items: Vec<String>| {
            items
                .iter()
                .map(|v| csv_cell(v))
                .collect::<Vec<_>>()
                .join(",")
                + "\r\n"
        };
        zip.write_all(line(spec.columns.clone()).as_bytes())?;
        for row in rows {
            zip.write_all(line(spec.columns.iter().map(|key| row.value(key)).collect()).as_bytes())?
        }
    } else {
        let mut book = Workbook::new();
        let ws = book.add_worksheet_with_constant_memory();
        ws.set_name("收集结果")?;
        let heading = Format::new()
            .set_bold()
            .set_background_color(Color::RGB(0x3057CC))
            .set_font_color(Color::White);
        ws.set_freeze_panes(1, 1)?.set_row_height(0, 26)?;
        ws.autofilter(0, 0, rows.len() as u32, spec.columns.len() as u16 - 1)?;
        for (i, key) in spec.columns.iter().enumerate() {
            let width = if key == "编号" {
                10.
            } else if key == "提交时间" {
                24.
            } else {
                28.
            };
            ws.set_column_width(i as u16, width)?
                .write_string_with_format(0, i as u16, key, &heading)?;
        }
        let cell = Format::new()
            .set_text_wrap()
            .set_align(rust_xlsxwriter::FormatAlign::Top);
        for (i, row) in rows.iter().enumerate() {
            for (j, key) in spec.columns.iter().enumerate() {
                ws.write_string_with_format(i as u32 + 1, j as u16, row.value(key), &cell)?;
            }
        }
        let mut temp = tempfile::tempfile()?;
        book.save_to_writer(&mut temp)?;
        temp.rewind()?;
        io::copy(&mut temp, zip)?;
    }
    Ok(())
}
fn sheet(row: &Row, fields: &[String]) -> String {
    let mut md = format!(
        "# 答卷 {}\n\n提交时间（北京时间） {}\n\n",
        row.value("编号"),
        row.value("提交时间")
    );
    for key in fields {
        let value = row
            .answers
            .get(key)
            .and_then(|v| v.md.clone())
            .unwrap_or_else(|| escape(&row.value(key)));
        let _ = writeln!(md, "## {}\n\n{}\n", escape(key), value);
    }
    md
}
struct Packager<'a> {
    app: &'a App,
    job: &'a str,
    plan: &'a Plan,
    total: u64,
    done: u64,
    progress: i64,
    manifest: String,
}
impl Packager<'_> {
    fn attach<W: Write + Seek>(
        &mut self,
        zip: &mut ZipWriter<W>,
        names: &mut Names,
        group: &str,
        row: &Row,
        f: &Attachment,
    ) -> Result<()> {
        let rule = self
            .plan
            .files
            .get(&f.field)
            .or_else(|| self.plan.files.get(""))
            .expect("default path");
        let path = start(zip, names, &expand(rule, row, Some(f)), false)?;
        let source = Handle::current().block_on(self.app.objects.open(&f.key))?;
        let mut reader = SyncIoBridge::new(source);
        let mut data = vec![0; 256 * 1024];
        let mut hash = Sha256::new();
        loop {
            let n = reader.read(&mut data)?;
            if n == 0 {
                break;
            }
            hash.update(&data[..n]);
            zip.write_all(&data[..n])?;
            self.done += n as u64;
            let p = 45 + (self.done * 50 / self.total.max(1)) as i64;
            if p > self.progress + 2 {
                Handle::current()
                    .block_on(export::progress(self.app, self.job, p, "写入附件与分包"))
                    .map_err(|_| anyhow::anyhow!("job no longer active"))?;
                self.progress = p;
            }
        }
        ensure!(
            format!("{:x}", hash.finalize()) == f.sha256,
            "object changed"
        );
        let _ = writeln!(
            self.manifest,
            "{}",
            serde_json::json!({"编号":row.seq,"字段":f.field,"原名":f.name,"分包":group,"路径":path,"字节":f.size,"sha256":f.sha256})
        );
        Ok(())
    }
    fn selected<W: Write + Seek>(
        &mut self,
        zip: &mut ZipWriter<W>,
        names: &mut Names,
        group: &str,
        row: &Row,
        fields: &[String],
        all: bool,
    ) -> Result<()> {
        if all
            || fields
                .iter()
                .any(|k| self.plan.field(k).is_none_or(|f| f.kind != Kind::File))
        {
            let path = if all {
                expand(
                    self.plan.report.as_deref().unwrap_or("{编号}.md"),
                    row,
                    None,
                )
            } else {
                format!("{}.md", row.value("编号"))
            };
            start(zip, names, &path, true)?;
            zip.write_all(sheet(row, fields).as_bytes())?;
        }
        for f in &row.files {
            if all || fields.contains(&f.field) {
                self.attach(zip, names, group, row, f)?
            }
        }
        Ok(())
    }
}
pub fn write(app: &App, job: &str, pkg: Package, upload: &mut dyn Upload) -> Result<u64> {
    let Package {
        plan,
        rows,
        report,
        summary,
    } = pkg;
    let mut sink = Sink { upload, size: 0 };
    let mut buffer = BufWriter::with_capacity(256 * 1024, &mut sink);
    let mut zip = ZipWriter::new_stream(&mut buffer);
    let mut names = Names::default();
    start(&mut zip, &mut names, "收集统计.md", true)?;
    zip.write_all(report.as_bytes())?;
    if let Some(text) = summary {
        start(&mut zip, &mut names, "智能汇总.txt", true)?;
        zip.write_all(text.as_bytes())?;
    }
    for t in &plan.tables {
        start(&mut zip, &mut names, &t.path, t.path.ends_with(".csv"))?;
        table(&mut zip, t, &rows)?
    }
    let mut worker = Packager {
        app,
        job,
        plan: &plan,
        total: rows.iter().flat_map(|r| &r.files).map(|f| f.size).sum(),
        done: 0,
        progress: 40,
        manifest: String::new(),
    };
    let all = plan
        .fields()
        .map(|f| f.name.clone())
        .chain(plan.targets().cloned())
        .collect::<Vec<_>>();
    for r in &rows {
        if let Some(bundle) = &plan.bundle {
            let name = start(&mut zip, &mut names, &expand(bundle, r, None), false)?;
            let mut inner = ZipWriter::new_stream(&mut zip);
            worker.selected(&mut inner, &mut Names::default(), &name, r, &all, true)?;
            inner.finish()?;
            continue;
        }
        if let Some(t) = &plan.report {
            start(&mut zip, &mut names, &expand(t, r, None), true)?;
            zip.write_all(sheet(r, &all).as_bytes())?;
        }
        for f in &r.files {
            if !plan.groups.iter().any(|g| g.fields.contains(&f.field)) {
                worker.attach(&mut zip, &mut names, "", r, f)?
            }
        }
    }
    for g in &plan.groups {
        let mut groups = BTreeMap::<(String, i64), Vec<&Row>>::new();
        for r in &rows {
            if !g.fields.iter().any(|k| !r.value(k).is_empty()) {
                continue;
            }
            groups
                .entry((expand(&g.path, r, None), if g.combined { 0 } else { r.seq }))
                .or_default()
                .push(r);
        }
        for ((path, _), members) in groups {
            let name = start(&mut zip, &mut names, &path, false)?;
            let mut inner = ZipWriter::new_stream(&mut zip);
            let mut used = Names::default();
            for r in members {
                worker.selected(&mut inner, &mut used, &name, r, &g.fields, false)?
            }
            inner.finish()?;
        }
    }
    if !worker.manifest.is_empty() {
        start(&mut zip, &mut names, "附件清单.jsonl", true)?;
        zip.write_all(worker.manifest.as_bytes())?;
    }
    zip.finish()?;
    buffer.flush()?;
    drop(buffer);
    Ok(sink.size)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_safe_and_unique() {
        let mut used = Names::default();
        assert_eq!(used.allocate("组/CON.txt"), "组/_CON.txt");
        assert_eq!(used.allocate("组/con.txt"), "组/_con (2).txt");
        assert_eq!(used.allocate("组"), "组 (2)");
        assert_eq!(clean("../a/b"), "_a_b");
        assert_eq!(csv_cell(" =A1"), "\"' =A1\"");
        assert_eq!(csv_cell("a\"b"), "\"a\"\"b\"");
    }
}
