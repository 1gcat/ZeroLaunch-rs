//! 验证系统字体枚举不产生 fontdb 损坏字体告警，且返回可用字体名称。

use std::io;
use std::sync::{Arc, Mutex};

use tracing_subscriber::fmt::MakeWriter;
use zerolaunch_rs_lib::utils::font_database;

/// 将 tracing 输出写入共享内存缓冲区的 writer 工厂。
///
/// 仅限本集成测试使用，用于断言字体枚举过程不产生第三方库 WARN 日志。
#[derive(Clone)]
struct CaptureMakeWriter {
    /// 共享日志字节缓冲区，由多个线程并发写入。
    buffer: Arc<Mutex<Vec<u8>>>,
}

/// 单次写入句柄，持有对共享日志缓冲区的引用。
///
/// 仅限本集成测试使用。
struct CaptureWriter {
    /// 指向 `CaptureMakeWriter` 持有的共享缓冲区。
    buffer: Arc<Mutex<Vec<u8>>>,
}

impl<'a> MakeWriter<'a> for CaptureMakeWriter {
    type Writer = CaptureWriter;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureWriter {
            buffer: Arc::clone(&self.buffer),
        }
    }
}

impl io::Write for CaptureWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.buffer.lock().expect("log buffer lock poisoned");
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 枚举系统字体应返回非空字体集合，且不触发 fontdb 的 malformed font 告警。
#[test]
fn get_fonts_enumerates_without_fontdb_warnings() {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = CaptureMakeWriter {
        buffer: Arc::clone(&buffer),
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .try_init();

    // 在未初始化 COM 的新线程上调用，验证与 Tokio worker 线程一致的调用环境。
    let fonts = std::thread::spawn(font_database::get_fonts)
        .join()
        .expect("font enumeration thread panicked");

    assert!(!fonts.is_empty(), "系统字体列表不应为空");
    assert!(
        fonts.iter().any(|name| name.eq_ignore_ascii_case("Arial")
            || name.eq_ignore_ascii_case("Segoe UI")
            || name.eq_ignore_ascii_case("Consolas")),
        "系统字体列表应包含常见 Windows 字体，实际前 10 项: {:?}",
        fonts.iter().take(10).collect::<Vec<_>>()
    );

    let logs =
        String::from_utf8_lossy(&buffer.lock().expect("log buffer lock poisoned")).into_owned();
    assert!(
        !logs.contains("fontdb") && !logs.contains("Failed to load a font face"),
        "枚举系统字体不应输出 fontdb 告警日志，实际日志:\n{logs}"
    );
}
