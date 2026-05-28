# obs-tui · Design

> Phase 2/3 deliverable. P1 内只占位。

## 目标

抽取 td / ngr / iop 三个 TUI 共用的组件，避免每个工具重新发明。

## 组件清单

### P2（td + ngr 共用）
- **`FlowListWidget`**：可滚动的 flow 表格（src/dst/proto/bytes/duration）；上下键 / vim hjkl 导航；Enter 钻取到 detail pane。
- **`HexDumpPane`**：把 `Bytes` 渲染成 hex + ASCII 两列；高亮匹配区域。
- **`StatusBar`**：底部状态栏（capture stats、help 提示）。
- **`KeybindingOverlay`**：按 `?` 弹出当前 mode 的快捷键 cheatsheet（学 zellij）。
- **`Theme`**：枚举主题（dark / light / cool / warm），统一调色。

### P3（iop 用）
- **`ProcessListWidget`**：htop 风格 process 表；可排序 column header；CPU/Mem/IO 多 view。
- **`Sparkline`**：单行迷你曲线，画过去 60 秒 throughput。
- **`SortableTable`**：通用可排序表格（ProcessListWidget 的底层）。

## App trait

```rust
pub trait App {
    type Event;
    fn handle_event(&mut self, ev: Self::Event) -> EventOutcome;
    fn render(&mut self, frame: &mut Frame<'_>);
    fn tick(&mut self);  // 周期性回调（重绘 sparkline 等）
}

pub enum EventOutcome { Continue, Quit, Redraw }
```

工具 main：

```rust
let mut app = MyToolApp::new();
let mut terminal = ratatui::init();
loop {
    terminal.draw(|f| app.render(f))?;
    if let Some(ev) = crossterm_event_with_timeout(100ms)? {
        match app.handle_event(ev) {
            EventOutcome::Quit => break,
            _ => {},
        }
    } else {
        app.tick();
    }
}
ratatui::restore();
```

## Event loop 模型

异步 + 同步混合：
- 主线程跑 ratatui draw loop（同步）
- 后台 task 拉 NetEvent（async），用 `mpsc::channel` 转交给 UI
- crossterm 事件用 `tokio::task::spawn_blocking` 包装

参考 [ratatui 官方 async-template](https://github.com/ratatui-org/templates)。

## 主题

```rust
pub struct Theme {
    pub fg_normal: Color,
    pub fg_dim: Color,
    pub fg_accent: Color,
    pub bg_normal: Color,
    pub bg_selected: Color,
    pub status_ok: Color,
    pub status_warn: Color,
    pub status_error: Color,
}

impl Theme {
    pub const DARK: Self = ...;
    pub const LIGHT: Self = ...;
    pub const COOL: Self = ...;
    pub const WARM: Self = ...;
}
```

## 测试

ratatui 提供 `TestBackend`：

```rust
let backend = TestBackend::new(80, 24);
let mut terminal = Terminal::new(backend)?;
terminal.draw(|f| widget.render(f))?;
let buffer = terminal.backend().buffer();
insta::assert_snapshot!(buffer.to_string());
```

每个 widget 写 ≥ 3 个 snapshot test（空 / 单条 / 多条）。

## 不在范围内

- ❌ 工具特有的业务逻辑（保留在工具 repo）
- ❌ 鼠标支持（ratatui 还在迭代；P3 再加）
