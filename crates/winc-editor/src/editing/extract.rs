use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use winc_config::{ExtractMode, ExtractRules};
use winc_core::{LineEnding, Lines};
use winc_search::Matcher;
pub use winc_search::{Options, fold_key};

use crate::Content;

#[doc = "提取过程的资源预算。"]
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    #[doc = "正文与来源映射的总字节预算。"]
    pub output_bytes: usize,
    #[doc = "聚合键、原文及上下文范围的估算字节预算。"]
    pub working_bytes: usize,
    #[doc = "最多不同统计字符串数。"]
    pub distinct: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            output_bytes: 64 << 20,
            working_bytes: 64 << 20,
            distinct: 100_000,
        }
    }
}

#[doc = "完整提取未能完成的原因；错误结果不包含可发布的部分正文。"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    #[doc = "操作已取消。"]
    Cancelled,
    #[doc = "空查询。"]
    EmptyQuery,
    #[doc = "提取规则无效。"]
    InvalidRules,
    #[doc = "正则无法编译。"]
    Pattern(String),
    #[doc = "正则回溯达到引擎上限。"]
    Backtracking,
    #[doc = "大文件暂不支持跨行匹配。"]
    LargeMultiline,
    #[doc = "大文件有无法完整访问的超长行。"]
    OverlongLine,
    #[doc = "大文件原文已变化。"]
    SourceChanged,
    #[doc = "读取失败。"]
    Read(String),
    #[doc = "输出超过预算。"]
    OutputLimit,
    #[doc = "工作内存超过预算。"]
    WorkingLimit,
    #[doc = "统计不同字符串数超过预算。"]
    DistinctLimit,
}

#[doc = "输出记录到快照原文的映射，位置均为字符偏移。"]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    #[doc = "输出记录的起始字符偏移。"]
    pub output: usize,
    #[doc = "输出记录的结束字符偏移，不含记录分隔换行。"]
    pub end: usize,
    #[doc = "原文字符偏移；统计记录指第一次出现。"]
    pub source: usize,
}

#[doc = "完整扫描后得到的提取结果。"]
#[derive(Debug, Clone)]
pub struct ResultText {
    #[doc = "保持原始空白的完整正文。"]
    pub text: String,
    #[doc = "每条输出记录的来源。"]
    pub origins: Vec<Origin>,
    #[doc = "查询的完整匹配次数，包括空匹配及被统计忽略的匹配。"]
    pub matches: usize,
    #[doc = "空匹配次数。"]
    pub empty_matches: usize,
    #[doc = "输出记录数，不含 CSV 表头或上下文分隔符。"]
    pub records: usize,
}

#[doc = "复制当前内容；大文件只复制句柄和片段表，不展开全文。\n\n# Errors\n\n大文件句柄无法复制时返回读取错误。"]
pub fn snapshot(content: &Content) -> Result<Content, Error> {
    match content {
        Content::Rope(rope) => Ok(Content::Rope(rope.clone())),
        Content::Large(large) => large
            .try_clone()
            .map(|large| Content::Large(Box::new(large)))
            .map_err(|e| Error::Read(e.to_string())),
    }
}

#[doc = "一次提取的只读输入，调用方在后台线程执行。"]
pub struct Request<'a> {
    #[doc = "点击时的文本快照。"]
    pub content: &'a Content,
    #[doc = "来源文件的显示名称。"]
    pub name: &'a str,
    #[doc = "点击时的查询。"]
    pub query: &'a str,
    #[doc = "点击时的查找选项。"]
    pub options: Options,
    #[doc = "点击时的提取规则。"]
    pub rules: &'a ExtractRules,
    #[doc = "输出记录行尾。"]
    pub ending: LineEnding,
    #[doc = "资源预算。"]
    pub limits: Limits,
    #[doc = "取消标记。"]
    pub cancelled: &'a AtomicBool,
    #[doc = "已扫描行数。"]
    pub progress: &'a AtomicUsize,
}

struct Frequency {
    text: String,
    count: usize,
    first: usize,
    source: usize,
}

struct Builder<'a> {
    request: &'a Request<'a>,
    result: ResultText,
    output_chars: usize,
    ranges: Vec<(usize, usize)>,
    frequencies: HashMap<String, Frequency>,
    ignored: HashSet<String>,
    working: usize,
}

impl Request<'_> {
    #[doc = "扫描整个快照并生成结果。只有完整成功才返回正文。\n\n# Errors\n\n取消、无效查询、读取失败、原文变化或达到预算时返回对应错误。"]
    pub fn run(&self) -> Result<ResultText, Error> {
        if self.query.is_empty() {
            return Err(Error::EmptyQuery);
        }
        if !self.rules.valid() {
            return Err(Error::InvalidRules);
        }
        self.check()?;
        let matcher = Matcher::new(self.query, self.options)
            .map_err(Error::Pattern)?
            .with_empty_matches();
        if let Content::Large(large) = self.content {
            if matcher.is_multiline() {
                return Err(Error::LargeMultiline);
            }
            if large.has_overlong_lines() {
                return Err(Error::OverlongLine);
            }
        }
        let mut builder = Builder {
            request: self,
            result: ResultText {
                text: String::new(),
                origins: Vec::new(),
                matches: 0,
                empty_matches: 0,
                records: 0,
            },
            output_chars: 0,
            ranges: Vec::new(),
            frequencies: HashMap::new(),
            ignored: HashSet::new(),
            working: 0,
        };
        if self.rules.statistics {
            for text in &self.rules.ignored {
                self.check()?;
                builder.reserve_work(text.len().saturating_mul(2).saturating_add(64))?;
                builder.ignored.insert(builder.key(text));
            }
        }
        if matcher.is_multiline() {
            let mut joined = String::new();
            let mut starts = Vec::new();
            visit(
                self.content,
                self.cancelled,
                self.limits.working_bytes,
                |_, start, text| {
                    self.check()?;
                    if joined
                        .len()
                        .saturating_add(text.len())
                        .saturating_add(starts.len().saturating_mul(8))
                        .saturating_add(9)
                        > self.limits.working_bytes
                    {
                        return Err(Error::WorkingLimit);
                    }
                    if !starts.is_empty() {
                        joined.push('\n');
                    }
                    joined.push_str(text);
                    starts.push(start);
                    Ok(())
                },
            )?;
            builder.reserve_work(joined.len() + starts.len() * 8)?;
            let mut error = None;
            matcher.scan_joined(&joined, &starts, |found| {
                let text = self.content.text_range(
                    found.range.0,
                    found.range.1,
                    self.limits.working_bytes as u64,
                );
                let step = match text {
                    Some(text) => builder.found(found.line, found.last, found.range.0, &text),
                    None => Err(Error::WorkingLimit),
                };
                if let Err(failure) = step {
                    error = Some(failure);
                    return ControlFlow::Break(());
                }
                ControlFlow::Continue(())
            });
            if let Some(error) = error {
                return Err(error);
            }
            self.progress.store(starts.len(), Ordering::Relaxed);
        } else {
            visit(
                self.content,
                self.cancelled,
                self.limits.working_bytes,
                |line, start, text| {
                    let mut error = None;
                    let mut previous_byte = 0;
                    let mut source = start;
                    let _ = matcher.find_all(text, |from, to| {
                        source += text[previous_byte..from].chars().count();
                        previous_byte = from;
                        if let Err(failure) = builder.found(line, line, source, &text[from..to]) {
                            error = Some(failure);
                            return ControlFlow::Break(());
                        }
                        ControlFlow::Continue(())
                    });
                    if let Some(error) = error {
                        return Err(error);
                    }
                    self.progress.store(line + 1, Ordering::Relaxed);
                    if matcher.gave_up() {
                        return Err(Error::Backtracking);
                    }
                    Ok(())
                },
            )?;
        }
        if matcher.gave_up() {
            return Err(Error::Backtracking);
        }
        builder.finish()?;
        self.check()?;
        Ok(builder.result)
    }

    fn check(&self) -> Result<(), Error> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if let Content::Large(large) = self.content
            && large.original_changed()
        {
            return Err(Error::SourceChanged);
        }
        Ok(())
    }
}

impl Builder<'_> {
    fn key(&self, text: &str) -> String {
        if self.request.options.case_sensitive {
            text.to_owned()
        } else {
            fold_key(text)
        }
    }

    fn reserve_work(&mut self, bytes: usize) -> Result<(), Error> {
        self.working = self.working.saturating_add(bytes);
        if self.working > self.request.limits.working_bytes {
            Err(Error::WorkingLimit)
        } else {
            Ok(())
        }
    }

    fn append(&mut self, text: &str) -> Result<(), Error> {
        let total = self
            .result
            .text
            .len()
            .saturating_add(text.len())
            .saturating_add(
                self.result
                    .origins
                    .len()
                    .saturating_mul(std::mem::size_of::<Origin>()),
            );
        if total > self.request.limits.output_bytes {
            return Err(Error::OutputLimit);
        }
        self.result.text.push_str(text);
        self.output_chars += text.chars().count();
        Ok(())
    }

    fn record(&mut self, text: &str, source: usize) -> Result<(), Error> {
        self.result.origins.push(Origin {
            output: self.output_chars,
            end: self.output_chars + text.chars().count(),
            source,
        });
        self.append(text)?;
        self.append(self.request.ending.as_str())?;
        self.result.records += 1;
        Ok(())
    }

    fn found(&mut self, line: usize, last: usize, source: usize, text: &str) -> Result<(), Error> {
        if self.request.cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        self.result.matches += 1;
        self.result.empty_matches += usize::from(text.is_empty());
        let rules = self.request.rules;
        if rules.statistics {
            if text.is_empty() {
                return Ok(());
            }
            if text.len().saturating_mul(2).saturating_add(self.working)
                > self.request.limits.working_bytes
            {
                return Err(Error::WorkingLimit);
            }
            let key = self.key(text);
            if self.ignored.contains(&key) {
                return Ok(());
            }
            if let Some(entry) = self.frequencies.get_mut(&key) {
                entry.count += 1;
                return Ok(());
            }
            if self.frequencies.len() >= self.request.limits.distinct {
                return Err(Error::DistinctLimit);
            }
            self.reserve_work(key.len().saturating_add(text.len()).saturating_add(128))?;
            self.frequencies.insert(
                key,
                Frequency {
                    text: text.into(),
                    count: 1,
                    first: self.result.matches,
                    source,
                },
            );
        } else {
            match rules.mode {
                ExtractMode::Matches => self.record(text, source)?,
                ExtractMode::FileName if self.result.records == 0 => {
                    self.record(self.request.name, source)?
                }
                ExtractMode::FileName => (),
                ExtractMode::LocatedLines | ExtractMode::Lines => {
                    let from = line.saturating_sub(rules.before);
                    let to = last
                        .saturating_add(rules.after)
                        .min(self.request.content.line_count().saturating_sub(1));
                    if let Some(previous) = self.ranges.last_mut()
                        && from <= previous.1.saturating_add(1)
                    {
                        previous.1 = previous.1.max(to);
                        return Ok(());
                    }
                    self.reserve_work(std::mem::size_of::<(usize, usize)>())?;
                    self.ranges.push((from, to));
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Error> {
        let rules = self.request.rules;
        if rules.statistics {
            let mut frequencies: Vec<_> = self
                .frequencies
                .drain()
                .map(|(_, frequency)| frequency)
                .collect();
            frequencies.sort_unstable_by(|a, b| b.count.cmp(&a.count).then(a.first.cmp(&b.first)));
            let delimiter = rules.csv.delimiter();
            self.append(&format!("字符串{delimiter}次数"))?;
            self.append(self.request.ending.as_str())?;
            for frequency in frequencies.into_iter().take(rules.limit) {
                self.request.check()?;
                let text = csv_field(&frequency.text, delimiter);
                self.record(
                    &format!("{text}{delimiter}{}", frequency.count),
                    frequency.source,
                )?;
            }
        } else if !self.ranges.is_empty() {
            let mut group = 0;
            visit(
                self.request.content,
                self.request.cancelled,
                self.request.limits.working_bytes,
                |line, start, text| {
                    while group < self.ranges.len() && line > self.ranges[group].1 {
                        group += 1;
                    }
                    if group >= self.ranges.len() || line < self.ranges[group].0 {
                        return Ok(());
                    }
                    if group > 0
                        && line == self.ranges[group].0
                        && (rules.before > 0 || rules.after > 0)
                        && !rules.separator.is_empty()
                    {
                        self.append(&rules.separator)?;
                        self.append(self.request.ending.as_str())?;
                    }
                    if rules.mode == ExtractMode::LocatedLines {
                        self.record(&format!("{}:{}:{text}", self.request.name, line + 1), start)
                    } else {
                        self.record(text, start)
                    }
                },
            )?;
        }
        Ok(())
    }
}

fn csv_field(text: &str, delimiter: char) -> String {
    if text.contains([delimiter, '"', '\r', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

fn visit(
    content: &Content,
    cancelled: &AtomicBool,
    max_line_bytes: usize,
    mut f: impl FnMut(usize, usize, &str) -> Result<(), Error>,
) -> Result<(), Error> {
    match content {
        Content::Rope(rope) => {
            let mut result = Ok(());
            rope.visit_lines(0, usize::MAX, |line, start, text| {
                result = if cancelled.load(Ordering::Relaxed) {
                    Err(Error::Cancelled)
                } else {
                    f(line, start, text)
                };
                if result.is_err() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            });
            result
        }
        Content::Large(large) => {
            let mut sink = LineSink {
                f: &mut f,
                cancelled,
                max_line_bytes,
                buffer: Vec::new(),
                line: 0,
                start: 0,
                failure: None,
            };
            let result = large.write_to(&mut sink);
            if let Some(error) = sink.failure.take() {
                return Err(error);
            }
            result.map_err(|error| Error::Read(error.to_string()))?;
            let result = sink.emit(false);
            if let Some(error) = sink.failure.take() {
                return Err(error);
            }
            result.map_err(|error| Error::Read(error.to_string()))?;
            Ok(())
        }
    }
}

struct LineSink<'a, F> {
    f: &'a mut F,
    cancelled: &'a AtomicBool,
    max_line_bytes: usize,
    buffer: Vec<u8>,
    line: usize,
    start: usize,
    failure: Option<Error>,
}

impl<F: FnMut(usize, usize, &str) -> Result<(), Error>> LineSink<'_, F> {
    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.buffer.len().saturating_add(bytes.len()) > self.max_line_bytes {
            self.failure = Some(Error::WorkingLimit);
            return Err(io::Error::other("提取行缓冲达到上限"));
        }
        self.buffer.extend_from_slice(bytes);
        Ok(())
    }

    fn emit(&mut self, newline: bool) -> io::Result<()> {
        let text = std::str::from_utf8(&self.buffer).map_err(io::Error::other)?;
        let chars = text.chars().count();
        let visible = if newline {
            text.strip_suffix('\r').unwrap_or(text)
        } else {
            text
        };
        if let Err(error) = (self.f)(self.line, self.start, visible) {
            self.failure = Some(error);
            return Err(io::Error::other("提取已停止"));
        }
        self.start += chars + usize::from(newline);
        self.line += 1;
        self.buffer.clear();
        Ok(())
    }
}

impl<F: FnMut(usize, usize, &str) -> Result<(), Error>> Write for LineSink<'_, F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.cancelled.load(Ordering::Relaxed) {
            self.failure = Some(Error::Cancelled);
            return Err(io::Error::other("提取已取消"));
        }
        let mut offset = 0;
        for at in memchr::memchr_iter(b'\n', bytes) {
            self.append(&bytes[offset..at])?;
            self.emit(true)?;
            offset = at + 1;
        }
        self.append(&bytes[offset..])?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
