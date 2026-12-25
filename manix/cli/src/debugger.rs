//! Talks to a running game over the engine's own `--remote-debug` protocol, the one the
//! editor uses. Packets are a little-endian length followed by one encoded Variant array.

use crate::engine;
use crate::process::temp_path;
use crate::report::{Problem, Result};
use serde_json::{Map, Value, json};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub struct Game {
    child: Child,
    stream: TcpStream,
    buffer: Vec<u8>,
    thread: i64,
    log: PathBuf,
    keep_log: bool,
    /// Errors and dialogs the game reported over the connection, even if it silenced its log.
    pub reported: Vec<String>,
}

#[derive(Debug)]
pub struct Message {
    pub name: String,
    pub data: Vec<Value>,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub path: String,
    pub class: String,
    pub id: i64,
    pub scene: String,
}

impl Game {
    /// Starts the game without drawing or sound, running in real time.
    pub fn start_headless(project: &Path, scene: Option<&str>) -> Result<Self> {
        let mut command = engine::command(project)?;
        command.arg("--headless").args(scene.map(|s| ["--scene", s]).into_iter().flatten());
        let log = temp_path("game-log");
        let mut game = Self::start(command, &[], log.clone(), Duration::from_secs(20)).map_err(|e| {
            let text = fs::read_to_string(&log).unwrap_or_default();
            let _ = fs::remove_file(&log);
            format!("{e}:\n{}", crate::project::tail(&text, 10))
        })?;
        game.keep_log = false;
        Ok(game)
    }

    /// Runs `command` with the debugger connected, and `args` for the game itself. The log stays on disk.
    pub fn start(mut command: Command, args: &[String], log: PathBuf, limit: Duration) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let file = File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let mut child = command
            .args(["--remote-debug", &format!("tcp://127.0.0.1:{port}"), "--ignore-error-breaks", "--"])
            .args(args)
            .stdin(Stdio::null())
            .stdout(file.try_clone().map_err(|e| e.to_string())?)
            .stderr(file)
            .spawn()
            .map_err(|e| format!("cannot start the engine: {e}"))?;
        let start = Instant::now();
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    let ended = child.try_wait().ok().flatten().is_some();
                    if ended || start.elapsed() > limit {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("the game did not start".into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e.to_string()),
            }
        };
        stream.set_nonblocking(false).map_err(|e| e.to_string())?;
        let mut game = Self { child, stream, buffer: Vec::new(), thread: 1, log, keep_log: true, reported: Vec::new() };
        game.wait_for("set_pid", limit)?;
        Ok(game)
    }

    pub fn send(&mut self, name: &str, data: &Value) -> Result<()> {
        let mut body = Vec::new();
        encode(&json!([name, self.thread, data]), &mut body)?;
        let length = u32::try_from(body.len()).map_err(|e| e.to_string())?;
        let mut packet = length.to_le_bytes().to_vec();
        packet.extend(body);
        self.stream.write_all(&packet).map_err(|e| format!("the game closed the connection: {e}"))
    }

    /// Reads messages until `name` arrives.
    pub fn wait_for(&mut self, name: &str, limit: Duration) -> Result<Message> {
        let end = Instant::now() + limit;
        while let Some(message) = self.next(end)? {
            if message.name == name {
                return Ok(message);
            }
        }
        Err(format!("the game did not answer with {name} within {}s", limit.as_secs()))
    }

    /// Lets the game run, reading what it sends so that it never blocks.
    pub fn idle(&mut self, time: Duration) -> Result<()> {
        let end = Instant::now() + time;
        while self.next(end)?.is_some() {}
        Ok(())
    }

    /// The next message, or `None` when `end` comes first.
    pub fn next(&mut self, end: Instant) -> Result<Option<Message>> {
        loop {
            if let Some(packet) = self.take_packet()? {
                let text = |i: usize| packet.data.get(i).and_then(Value::as_str).unwrap_or_default().to_owned();
                match packet.name.as_str() {
                    // Fields 7, 8 and 9: the failed check, its explanation, and whether it is only a warning.
                    "error" if packet.data.get(9) == Some(&Value::Bool(false)) => {
                        self.reported.push(if text(8).is_empty() { text(7) } else { text(8) });
                    }
                    "game_view:alert" => self.reported.push(text(0)),
                    _ => {}
                }
                return Ok(Some(packet));
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
            let mut chunk = [0u8; 65536];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Err("the game ended early".into()),
                Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("lost the game: {e}")),
            }
        }
    }

    fn take_packet(&mut self) -> Result<Option<Message>> {
        let Some(head) = self.buffer.first_chunk::<4>() else { return Ok(None) };
        let length = u32::from_le_bytes(*head) as usize;
        if self.buffer.len() < 4 + length {
            return Ok(None);
        }
        let packet: Vec<u8> = self.buffer.drain(..4 + length).skip(4).collect();
        match (Reader { bytes: &packet }).variant()? {
            Value::Array(parts) => match <[Value; 3]>::try_from(parts) {
                Ok([Value::String(name), _, Value::Array(data)]) => Ok(Some(Message { name, data })),
                _ => Err("unexpected debugger message".into()),
            },
            _ => Err("unexpected debugger message".into()),
        }
    }

    pub fn tree(&mut self) -> Result<Vec<Node>> {
        self.send("scene:request_scene_tree", &json!([]))?;
        let data = self.wait_for("scene:scene_tree", Duration::from_secs(10))?.data;
        // Flat, depth first: child count, name, class, id, scene file, flags.
        let mut nodes = Vec::new();
        let mut parents: Vec<(String, i64)> = Vec::new();
        for item in data.as_chunks::<6>().0 {
            let text = |i: usize| item[i].as_str().unwrap_or_default().to_owned();
            while parents.last().is_some_and(|(_, left)| *left == 0) {
                parents.pop();
            }
            let base = parents.last_mut().map(|(path, left)| {
                *left -= 1;
                path.clone()
            });
            let path = format!("{}/{}", base.unwrap_or_default(), text(1));
            parents.push((path.clone(), item[0].as_i64().unwrap_or(0)));
            nodes.push(Node { path, class: text(2), id: item[3].as_i64().unwrap_or(0), scene: text(4) });
        }
        Ok(nodes)
    }

    pub fn find(&mut self, path: &str) -> Result<Node> {
        let nodes = self.tree()?;
        nodes.iter().find(|n| n.path == path).cloned().ok_or_else(|| {
            let paths: Vec<_> = nodes.iter().map(|n| n.path.as_str()).collect();
            format!("no node {path}. The game has: {}", paths.join(", "))
        })
    }

    pub fn properties(&mut self, node: &Node) -> Result<Map<String, Value>> {
        self.send("scene:inspect_objects", &json!([[node.id], false]))?;
        let data = self.wait_for("scene:inspect_objects", Duration::from_secs(10))?.data;
        let mut all = Map::new();
        for property in data.first().and_then(|o| o[2].as_array()).into_iter().flatten() {
            let (Some(name), Some(value)) = (property[0].as_str(), property.get(5)) else { continue };
            // Group headings of the inspector are sent as properties too.
            if property[4].as_i64().unwrap_or(0) & (64 | 128 | 256) != 0 {
                continue;
            }
            // Script and Rust fields arrive as "Members/x".
            all.insert(name.trim_start_matches("Members/").to_owned(), value.clone());
        }
        Ok(all)
    }

    pub fn set(&mut self, node: &Node, property: &str, value: &Value) -> Result<()> {
        self.send("scene:set_object_property", &json!([node.id, property, value]))
    }

    /// Calls a method on `path`, which is relative to the root of `scene`.
    pub fn call(&mut self, scene: &str, path: &str, method: &str, args: &[Value]) -> Result<()> {
        self.send("scene:live_set_root", &json!(["/root", scene]))?;
        self.send("scene:live_node_path", &json!([path, 1]))?;
        let mut data = vec![json!(1), json!(method)];
        data.extend_from_slice(args);
        self.send("scene:live_node_call", &Value::Array(data))
    }

    /// Waits for the game to end by itself. `None` if it is still running after `limit`.
    pub fn wait(&mut self, limit: Duration) -> Option<ExitStatus> {
        let end = Instant::now() + limit;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(5)),
                _ => return None,
            }
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// The problems the game printed so far.
    pub fn problems(&self) -> Vec<Problem> {
        engine::scan_log(&String::from_utf8_lossy(&fs::read(&self.log).unwrap_or_default()))
    }

    /// Stops the game and returns the problems it printed.
    pub fn stop(mut self) -> Vec<Problem> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.problems()
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !self.keep_log {
            let _ = fs::remove_file(&self.log);
        }
    }
}

fn encode(value: &Value, out: &mut Vec<u8>) -> Result<()> {
    const WIDE: u32 = 1 << 16;
    let mut tag = |t: u32| out.extend(t.to_le_bytes());
    match value {
        Value::Null => tag(0),
        Value::Bool(b) => {
            tag(1);
            out.extend(u32::from(*b).to_le_bytes());
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                tag(2 | WIDE);
                out.extend(i.to_le_bytes());
            } else {
                tag(3 | WIDE);
                out.extend(n.as_f64().unwrap_or(f64::NAN).to_le_bytes());
            }
        }
        Value::String(s) => {
            tag(4);
            tag(u32::try_from(s.len()).map_err(|e| e.to_string())?);
            out.extend(s.as_bytes());
            out.resize(out.len().next_multiple_of(4), 0);
        }
        Value::Array(items) => {
            tag(28);
            tag(u32::try_from(items.len()).map_err(|e| e.to_string())?);
            for item in items {
                encode(item, out)?;
            }
        }
        // The one kind of object that can be sent: {"x": 1, "y": 2}, a Vector2i.
        Value::Object(o) => {
            let side = |k: &str| o.get(k).and_then(Value::as_i64).and_then(|n| i32::try_from(n).ok());
            let (Some(x), Some(y)) = (side("x"), side("y")) else {
                return Err("dictionaries cannot be sent to the game".into());
            };
            tag(6);
            out.extend(x.to_le_bytes());
            out.extend(y.to_le_bytes());
        }
    }
    Ok(())
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (head, rest) = self.bytes.split_first_chunk::<N>().ok_or("debugger message is cut short")?;
        self.bytes = rest;
        Ok(*head)
    }

    fn u32(&mut self) -> Result<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn text(&mut self, padded: bool) -> Result<String> {
        let length = self.u32()? as usize;
        let whole = if padded { length.next_multiple_of(4) } else { length };
        if self.bytes.len() < whole {
            return Err("debugger message is cut short".into());
        }
        let (text, rest) = self.bytes.split_at(whole);
        self.bytes = rest;
        Ok(String::from_utf8_lossy(&text[..length]).trim_end_matches('\0').to_owned())
    }

    fn numbers(&mut self, count: usize, wide: bool) -> Result<Value> {
        (0..count)
            .map(|_| {
                if wide {
                    self.take().map(f64::from_le_bytes)
                } else {
                    self.take().map(|b| f32::from_le_bytes(b).into())
                }
            })
            .map(|n| n.map(|n: f64| json!(n)))
            .collect()
    }

    fn integers(&mut self, count: usize) -> Result<Value> {
        (0..count).map(|_| self.take().map(|b| json!(i32::from_le_bytes(b)))).collect()
    }

    /// Element type of a typed container: 0 none, 1 built-in type, 2 class name, 3 script path.
    fn skip_type(&mut self, kind: u32) -> Result<()> {
        match kind {
            0 => {}
            1 => drop(self.u32()?),
            _ => drop(self.text(true)?),
        }
        Ok(())
    }

    fn variant(&mut self) -> Result<Value> {
        let header = self.u32()?;
        let wide = header & (1 << 16) != 0;
        Ok(match header & 0xff {
            0 => Value::Null,
            1 => json!(self.u32()? != 0),
            2 if wide => json!(i64::from_le_bytes(self.take()?)),
            2 => json!(i32::from_le_bytes(self.take()?)),
            3 if wide => json!(f64::from_le_bytes(self.take()?)),
            3 => json!(f32::from_le_bytes(self.take()?)),
            4 | 21 => Value::String(self.text(true)?),
            5 => self.numbers(2, wide)?,
            6 => self.integers(2)?,
            7 => self.numbers(4, wide)?,
            8 => self.integers(4)?,
            9 => self.numbers(3, wide)?,
            10 => self.integers(3)?,
            11 => self.numbers(6, wide)?,
            12 | 14 | 15 => self.numbers(4, wide)?,
            13 => self.integers(4)?,
            16 => self.numbers(6, wide)?,
            17 => self.numbers(9, wide)?,
            18 => self.numbers(12, wide)?,
            19 => self.numbers(16, wide)?,
            20 => self.numbers(4, false)?,
            22 => {
                let names = (self.u32()? & 0x7fff_ffff) as usize;
                let (subnames, flags) = (self.u32()? as usize, self.u32()?);
                let mut path = if flags & 1 != 0 { "/".to_owned() } else { String::new() };
                for i in 0..names + subnames {
                    path.push_str(if i >= names {
                        ":"
                    } else if i > 0 {
                        "/"
                    } else {
                        ""
                    });
                    path.push_str(&self.text(true)?);
                }
                Value::String(path)
            }
            23 => json!(u64::from_le_bytes(self.take()?)),
            24 if wide => json!({ "object": u64::from_le_bytes(self.take()?) }),
            24 => {
                let class = self.text(true)?;
                if class.is_empty() {
                    return Ok(Value::Null);
                }
                let count = self.u32()?;
                let mut fields = Map::new();
                for _ in 0..count {
                    let name = self.text(true)?;
                    fields.insert(name, self.variant()?);
                }
                json!({ "class": class, "fields": fields })
            }
            25 => Value::Null,
            26 => {
                let name = self.text(true)?;
                self.take::<8>()?;
                Value::String(name)
            }
            27 => {
                self.skip_type((header >> 16) & 3)?;
                self.skip_type((header >> 18) & 3)?;
                let count = self.u32()? & 0x7fff_ffff;
                let mut fields = Map::new();
                for _ in 0..count {
                    let key = match self.variant()? {
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    fields.insert(key, self.variant()?);
                }
                Value::Object(fields)
            }
            28 => {
                self.skip_type((header >> 16) & 3)?;
                let count = self.u32()? & 0x7fff_ffff;
                (0..count).map(|_| self.variant()).collect::<Result<_>>()?
            }
            29 => {
                let count = self.u32()? as usize;
                let whole = count.next_multiple_of(4).min(self.bytes.len());
                self.bytes = &self.bytes[whole..];
                json!(format!("{count} bytes"))
            }
            30 => {
                let count = self.u32()? as usize;
                self.integers(count)?
            }
            31 => {
                let count = self.u32()?;
                (0..count).map(|_| self.take().map(|b| json!(i64::from_le_bytes(b)))).collect::<Result<_>>()?
            }
            32 | 33 => {
                let count = self.u32()? as usize;
                self.numbers(count, header & 0xff == 33)?
            }
            34 => {
                let count = self.u32()?;
                (0..count).map(|_| self.text(true).map(Value::String)).collect::<Result<_>>()?
            }
            kind @ 35..=38 => {
                let count = self.u32()? as usize;
                let size = [2, 3, 4, 4][kind as usize - 35];
                self.numbers(count * size, wide && kind != 37)?
            }
            other => return Err(format!("unknown value type {other} in a debugger message")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_the_round_trip() {
        let value = json!(["héllo", 1, [true, 2.5, null], "", -7]);
        let mut bytes = Vec::new();
        encode(&value, &mut bytes).unwrap();
        assert_eq!((Reader { bytes: &bytes }).variant().unwrap(), value);
    }

    #[test]
    fn cut_messages_are_errors() {
        let mut bytes = Vec::new();
        encode(&json!(["hello", 1]), &mut bytes).unwrap();
        for end in 0..bytes.len() {
            assert!((Reader { bytes: &bytes[..end] }).variant().is_err());
        }
    }
}
