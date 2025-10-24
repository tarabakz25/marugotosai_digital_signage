use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use figlet_rs::FIGfont;
use noise::{NoiseFn, Perlin};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span, Text},
    widgets::{Paragraph, canvas::Canvas},
};
use std::f64::consts::TAU;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FPS: u64 = 30;
const SHADING_CHARS: [char; 10] = [' ', '.', ':', '-', '=', '+', '*', 'o', '#', '@'];
const TITLE_ASCII: [&str; 12] = [
    r" __      __       .__                                  __                                                             ",
    r"/  \    /  \ ____ |  |   ____  ____   _____   ____   _/  |_  ____                                                     ",
    r"\   \/\/   // __ \|  | _/ ___\/  _ \ /     \_/ __ \  \   __\/  _ \                                                    ",
    r" \        /\  ___/|  |_\  \__(  <_> )  Y Y  \  ___/   |  | (  <_> )                                                   ",
    r"  \__/\  /  \___  >____/\___  >____/|__|_|  /\___  >  |__|  \____/                                                    ",
    r"       \/       \/          \/            \/     \/                                                                   ",
    r"                           _____                                    __           ______________________ _________._._.",
    r"                          /     \ _____ _______ __ __  ____   _____/  |_  ____   \_   _____/\_   _____//   _____/| | |",
    r"                         /  \ /  \\__  \\_  __ \  |  \/ ___\ /  _ \   __\/  _ \   |    __)   |    __)_ \_____  \ | | |",
    r"                        /    Y    \/ __ \|  | \/  |  / /_/  >  <_> )  | (  <_> )  |     \    |        \/        \ \|\|",
    r"                        \____|__  (____  /__|  |____/\___  / \____/|__|  \____/   \___  /   /_______  /_______  / ____",
    r"                                \/     \/           /_____/                           \/            \/        \/  \/\/",
];
const MODE_DURATION: f64 = 18.0;

#[derive(Copy, Clone)]
enum AnimationMode {
    Blobfield,
    NeonWave,
    CyberRain,
}

struct AnimationApp {
    perlin: Perlin,
    rng: LcgRng,
    blobs: Vec<Blob>,
    wave: WaveState,
    matrix: MatrixState,
    bounds: (f64, f64),
    size: Rect,
    mode_index: usize,
    seconds_since_switch: f64,
    frame_counter: u64,
}

impl AnimationApp {
    fn new(size: Rect) -> Self {
        let bounds = canvas_extent(size);
        let mut rng = LcgRng::from_entropy();
        let perlin = Perlin::new(0);
        let blob_count = compute_blob_count(bounds);
        let blobs = make_blobs(bounds, blob_count, &mut rng);
        let mut matrix = MatrixState::new();
        matrix.resize(size.width as usize, size.height as usize, &mut rng);

        Self {
            perlin,
            rng,
            blobs,
            wave: WaveState::default(),
            matrix,
            bounds,
            size,
            mode_index: 0,
            seconds_since_switch: 0.0,
            frame_counter: 0,
        }
    }

    fn update(&mut self, dt: f64, elapsed: f64, size: Rect) {
        if size != self.size {
            self.on_resize(size);
        }

        self.seconds_since_switch += dt;
        if self.seconds_since_switch >= MODE_DURATION {
            self.seconds_since_switch = 0.0;
            self.mode_index = (self.mode_index + 1) % 3;
        }

        self.update_blobs(dt, elapsed);
        self.wave.update(dt);
        self.matrix
            .update(dt, self.size.height as usize, &mut self.rng);

        self.frame_counter = self.frame_counter.wrapping_add(1);
    }

    fn on_resize(&mut self, size: Rect) {
        self.size = size;
        self.bounds = canvas_extent(size);
        let blob_count = compute_blob_count(self.bounds);
        self.blobs = make_blobs(self.bounds, blob_count, &mut self.rng);
        self.matrix
            .resize(size.width as usize, size.height as usize, &mut self.rng);
    }

    fn update_blobs(&mut self, dt: f64, elapsed: f64) {
        for blob in &mut self.blobs {
            blob.step(dt, self.bounds, elapsed, &self.perlin);
        }
    }

    fn current_mode(&self) -> AnimationMode {
        match self.mode_index % 3 {
            0 => AnimationMode::Blobfield,
            1 => AnimationMode::NeonWave,
            _ => AnimationMode::CyberRain,
        }
    }

    fn render(&self, f: &mut Frame, size: Rect, elapsed: f64) {
        match self.current_mode() {
            AnimationMode::Blobfield => self.render_blobs(f, size, elapsed),
            AnimationMode::NeonWave => self.render_wave(f, size, elapsed),
            AnimationMode::CyberRain => self.render_matrix(f, size),
        }
    }

    fn render_blobs(&self, f: &mut Frame, size: Rect, time: f64) {
        let (half_width, half_height) = canvas_extent(size);
        let blobs = &self.blobs;
        let perlin = &self.perlin;

        let canvas = Canvas::default()
            .block(
                ratatui::widgets::Block::default()
                    .title("Marugoto Nebula")
                    .borders(ratatui::widgets::Borders::ALL),
            )
            .x_bounds([-half_width, half_width])
            .y_bounds([-half_height, half_height])
            .paint(|ctx| {
                for blob in blobs {
                    let reach = blob.max_extent();
                    let min_x = (blob.cx - reach).floor() as i32;
                    let max_x = (blob.cx + reach).ceil() as i32;
                    let min_y = (blob.cy - reach).floor() as i32;
                    let max_y = (blob.cy + reach).ceil() as i32;
                    let color_style = Style::default().fg(blob.color);

                    for x in min_x..=max_x {
                        let fx = x as f64;
                        if fx < -half_width || fx > half_width {
                            continue;
                        }

                        for y in min_y..=max_y {
                            let fy = y as f64;
                            if fy < -half_height || fy > half_height {
                                continue;
                            }

                            let dx = fx - blob.cx;
                            let dy = fy - blob.cy;
                            let distance = (dx * dx + dy * dy).sqrt();
                            let angle = dy.atan2(dx);
                            let radius = blob.radius_at(angle, perlin, time).max(0.1);

                            if distance > radius {
                                continue;
                            }

                            let normalized = 1.0 - (distance / radius).clamp(0.0, 1.0);
                            let tex = perlin.get([
                                blob.seed + dx * 0.12,
                                blob.seed * 0.5 + dy * 0.12,
                                time * 0.25,
                            ]);
                            let texture_component = (tex + 1.0) * 0.5;
                            let intensity =
                                (normalized * 0.7 + texture_component * 0.3).clamp(0.0, 1.0);
                            let mut idx = (intensity
                                * (SHADING_CHARS.len().saturating_sub(1) as f64))
                                .round() as usize;
                            idx = idx.min(SHADING_CHARS.len() - 1);
                            let symbol = SHADING_CHARS[idx];

                            let line = Line::styled(symbol.to_string(), color_style);
                            ctx.print(fx, fy, line);
                        }
                    }
                }

                paint_ascii_title(ctx);
            });

        f.render_widget(canvas, size);
    }

    fn render_wave(&self, f: &mut Frame, size: Rect, time: f64) {
        let (half_width, half_height) = canvas_extent(size);
        let phase = self.wave.phase;
        let palette = [' ', '.', ':', '-', '~', '*', 'o', '@'];

        let canvas = Canvas::default()
            .block(
                ratatui::widgets::Block::default()
                    .title("Neon Tide")
                    .borders(ratatui::widgets::Borders::ALL),
            )
            .x_bounds([-half_width, half_width])
            .y_bounds([-half_height, half_height])
            .paint(|ctx| {
                for xi in 0..size.width {
                    let fx = -half_width + xi as f64 + 0.5;
                    let norm = if half_width.abs() < f64::EPSILON {
                        0.0
                    } else {
                        fx / half_width
                    };
                    let wave = (norm * 3.5 + time * 1.2 + phase).sin()
                        + (norm * 6.8 - time * 0.8).cos() * 0.6
                        + (time * 0.4).sin() * 0.2;
                    let center = wave * half_height * 0.35;
                    let thickness = (wave.abs() * 0.5 + 0.4) * 12.0;
                    let start = (center - thickness).max(-half_height);
                    let end = (center + thickness).min(half_height);
                    let start_y = start.floor() as i32;
                    let end_y = end.ceil() as i32;

                    for yi in start_y..=end_y {
                        let fy = yi as f64;
                        let distance = (fy - center).abs();
                        let intensity = (1.0 - distance / thickness).clamp(0.0, 1.0);
                        let idx = (intensity.powf(1.3) * (palette.len() - 1) as f64)
                            .round()
                            .clamp(0.0, (palette.len() - 1) as f64)
                            as usize;
                        let glyph = palette[idx];
                        let color = if intensity > 0.75 {
                            Color::Rgb(120, 255, 250)
                        } else if intensity > 0.45 {
                            Color::Rgb(60, 200, 255)
                        } else {
                            Color::Rgb(20, 120, 200)
                        };
                        ctx.print(
                            fx,
                            fy,
                            Line::styled(glyph.to_string(), Style::default().fg(color)),
                        );
                    }
                }
                paint_ascii_title(ctx);
            });

        f.render_widget(canvas, size);
    }

    fn render_matrix(&self, f: &mut Frame, size: Rect) {
        let width = size.width as usize;
        let height = size.height as usize;
        let mut lines = Vec::with_capacity(height);
        let streams = &self.matrix.columns;
        let frame = self.frame_counter;
        let glyphs = ['0', '1', '░', '▒', '▓', '✶', '✹', '⋄'];

        for row in 0..height {
            let mut spans = Vec::with_capacity(width);
            let y = row as f64;

            for col in 0..width {
                let styled = if let Some(stream) = streams.get(col) {
                    if y >= stream.head - stream.length && y <= stream.head {
                        let intensity = 1.0 - (stream.head - y) / stream.length;
                        let hash = ((col as u64).wrapping_mul(73856093)
                            ^ (row as u64).wrapping_mul(19349663)
                            ^ frame.wrapping_mul(83492791))
                        .wrapping_mul(1664525);
                        let glyph_idx = (hash as usize) % glyphs.len();
                        let glyph = if stream.head - y < 0.8 {
                            '✢'
                        } else {
                            glyphs[glyph_idx]
                        };
                        let color = if stream.head - y < 0.8 {
                            Color::Rgb(180, 255, 200)
                        } else if intensity > 0.6 {
                            Color::Rgb(90, 230, 140)
                        } else {
                            Color::Rgb(30, 120, 80)
                        };
                        Some(Span::styled(glyph.to_string(), Style::default().fg(color)))
                    } else {
                        None
                    }
                } else {
                    None
                };

                spans.push(styled.unwrap_or_else(|| Span::raw(" ")));
            }
            lines.push(Line::from(spans));
        }

        overlay_ascii_title(&mut lines);

        let paragraph = Paragraph::new(lines).alignment(Alignment::Left).block(
            ratatui::widgets::Block::default()
                .title("Cyber Rain")
                .borders(ratatui::widgets::Borders::ALL),
        );

        f.render_widget(paragraph, size);
    }
}

#[derive(Default)]
struct WaveState {
    phase: f64,
}

impl WaveState {
    fn update(&mut self, dt: f64) {
        self.phase = (self.phase + dt * 0.7) % (TAU * 16.0);
    }
}

struct MatrixState {
    columns: Vec<MatrixColumn>,
}

impl MatrixState {
    fn new() -> Self {
        Self {
            columns: Vec::new(),
        }
    }

    fn resize(&mut self, width: usize, height: usize, rng: &mut LcgRng) {
        if self.columns.len() > width {
            self.columns.truncate(width);
        }
        while self.columns.len() < width {
            let mut column = MatrixColumn::default();
            column.reset(height, rng);
            self.columns.push(column);
        }
        let height_f = height as f64;
        for column in &mut self.columns {
            if column.length > height_f {
                column.length = height_f * 0.8;
            }
        }
    }

    fn update(&mut self, dt: f64, height: usize, rng: &mut LcgRng) {
        let height_f = height as f64;
        for column in &mut self.columns {
            if column.reset_delay > 0.0 {
                column.reset_delay -= dt;
                if column.reset_delay > 0.0 {
                    continue;
                }
            }

            column.head += column.speed * dt;
            if column.head - column.length > height_f + 4.0 {
                column.reset(height, rng);
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct MatrixColumn {
    head: f64,
    length: f64,
    speed: f64,
    reset_delay: f64,
}

impl MatrixColumn {
    fn reset(&mut self, height: usize, rng: &mut LcgRng) {
        let height_f = height as f64;
        self.length = rng
            .gen_range(inclusive_range(height_f * 0.25, height_f * 0.75))
            .max(4.0)
            .min((height_f * 0.9).max(4.0));
        self.speed = rng.gen_range(inclusive_range(12.0, 28.0));
        self.head = -rng.gen_range(inclusive_range(0.0, height_f * 0.6));
        self.reset_delay = rng.gen_range(inclusive_range(0.0, 0.6));
    }
}

fn paint_ascii_title(ctx: &mut ratatui::widgets::canvas::Context<'_>) {
    let title_style = Style::default().fg(Color::White);
    let start_y = (TITLE_ASCII.len() as f64 - 1.0) / 2.0;

    for (idx, line) in TITLE_ASCII.iter().enumerate() {
        let width = line.chars().count() as f64;
        let y = start_y - idx as f64;
        ctx.print(
            -width / 2.0,
            y,
            Line::styled((*line).to_string(), title_style),
        );
    }
}

fn overlay_ascii_title(lines: &mut [Line]) {
    if lines.is_empty() {
        return;
    }

    let height = lines.len();
    let width = lines[0].spans.len();
    if width == 0 {
        return;
    }

    let start_row = if height > TITLE_ASCII.len() {
        (height - TITLE_ASCII.len()) / 2
    } else {
        0
    };

    for (offset, text) in TITLE_ASCII.iter().enumerate() {
        let row = start_row + offset;
        if row >= height {
            break;
        }

        let line_chars: Vec<char> = text.chars().collect();
        let line_width = line_chars.len();
        let start_col = if width > line_width {
            (width - line_width) / 2
        } else {
            0
        };

        for (i, ch) in line_chars.into_iter().enumerate() {
            let col = start_col + i;
            if col >= width {
                break;
            }
            lines[row].spans[col] = Span::styled(ch.to_string(), Style::default().fg(Color::White));
        }
    }
}

fn compute_blob_count(bounds: (f64, f64)) -> usize {
    let approx = ((bounds.0 * bounds.1) / 260.0).round() as usize;
    approx.max(8).min(18)
}

struct LcgRng {
    state: u64,
}

impl LcgRng {
    fn from_entropy() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            | 1;
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        const A: u64 = 6364136223846793005;
        const C: u64 = 1442695040888963407;
        self.state = self.state.wrapping_mul(A).wrapping_add(C);
        self.state
    }

    fn next_f64(&mut self) -> f64 {
        const SCALE: f64 = (1u64 << 53) as f64;
        ((self.next_u64() >> 11) as f64) / SCALE
    }

    fn gen_range(&mut self, range: RangeInclusive<f64>) -> f64 {
        let start = *range.start();
        let end = *range.end();
        if (end - start).abs() < f64::EPSILON {
            return start;
        }
        let (min, max) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        min + (max - min) * self.next_f64()
    }
}

struct Blob {
    cx: f64,
    cy: f64,
    vx: f64,
    vy: f64,
    base_r: f64,
    noise_amp: f64,
    noise_freq: f64,
    axis_ratio: f64,
    color: Color,
    seed: f64,
    wander_amp: f64,
    motion_seed: f64,
}

impl Blob {
    fn step(&mut self, dt: f64, bounds: (f64, f64), time: f64, perlin: &Perlin) {
        let flow_x = perlin.get([self.motion_seed, time * 0.35, 5.0]);
        let flow_y = perlin.get([self.motion_seed + 97.0, time * 0.35, 11.0]);
        let vx = self.vx + flow_x * self.wander_amp;
        let vy = self.vy + flow_y * self.wander_amp;

        self.cx += vx * dt;
        self.cy += vy * dt;

        let (half_width, half_height) = bounds;
        let reach = self.max_extent();
        let wrap_x = half_width + reach;
        let wrap_y = half_height + reach;

        if self.cx < -wrap_x {
            self.cx += wrap_x * 2.0;
        } else if self.cx > wrap_x {
            self.cx -= wrap_x * 2.0;
        }

        if self.cy < -wrap_y {
            self.cy += wrap_y * 2.0;
        } else if self.cy > wrap_y {
            self.cy -= wrap_y * 2.0;
        }
    }

    fn radius_at(&self, angle: f64, perlin: &Perlin, time: f64) -> f64 {
        let noise_val = perlin.get([
            self.seed + angle.cos() * self.noise_freq,
            self.seed + angle.sin() * self.noise_freq,
            time,
        ]);
        let rx = self.base_r;
        let ry = self.base_r * self.axis_ratio.max(0.2);
        let denom = ((ry * angle.cos()).powi(2) + (rx * angle.sin()).powi(2))
            .sqrt()
            .max(0.1);
        let ellipse_radius = (rx * ry) / denom;
        let variation = noise_val * self.noise_amp;
        (ellipse_radius + variation).max(0.2)
    }

    fn max_extent(&self) -> f64 {
        let max_axis = self.base_r.max(self.base_r * self.axis_ratio);
        max_axis + self.noise_amp
    }
}

fn main() -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_app(&mut terminal);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    res
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<std::io::Stdout>>) -> Result<()> {
    let initial_area = terminal.size()?;
    let mut app = AnimationApp::new(initial_area);

    let mut last_frame = Instant::now();
    let frame_duration = Duration::from_millis(1000 / FPS);
    let app_start = Instant::now();

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f64();
        last_frame = now;

        let elapsed = app_start.elapsed().as_secs_f64();
        let current_size = terminal.size()?;
        app.update(dt, elapsed, current_size);

        terminal.draw(|f| app.render(f, current_size, elapsed))?;

        if event::poll(frame_duration)? {
            if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q') {
                    break;
                }
            }
        }
    }

    Ok(())
}

fn canvas_extent(area: Rect) -> (f64, f64) {
    let width = area.width as f64;
    let height = area.height as f64;
    (width / 2.0, height / 2.0)
}

#[allow(dead_code)]
fn ascii_centered_text(lines: &[&str]) -> Paragraph<'static> {
    let font = FIGfont::standard().unwrap();
    let mut figlet_lines = Vec::new();

    for line in lines {
        if let Some(figlet) = font.convert(line) {
            for figlet_line in figlet.to_string().lines() {
                figlet_lines.push(Line::from(figlet_line.to_owned()));
            }
        }
    }

    Paragraph::new(Text::from(figlet_lines)).alignment(Alignment::Center)
}

fn inclusive_range(min: f64, max: f64) -> RangeInclusive<f64> {
    if max < min { min..=min } else { min..=max }
}

fn make_blobs(bounds: (f64, f64), count: usize, rng: &mut LcgRng) -> Vec<Blob> {
    let colors = [
        Color::Magenta,
        Color::Blue,
        Color::Yellow,
        Color::Green,
        Color::Cyan,
        Color::Red,
        Color::LightMagenta,
        Color::LightCyan,
        Color::LightBlue,
        Color::LightYellow,
        Color::White,
    ];

    let (half_width, half_height) = bounds;
    let mut blobs = Vec::with_capacity(count);
    let width_cap = half_width.max(12.0) * 0.95;
    let height_cap = half_height.max(12.0) * 0.95;

    for i in 0..count {
        let big_lower = (width_cap * 0.82).max(24.0).min(width_cap);
        let big_upper = width_cap;
        let regular_lower = (width_cap * 0.4).max(10.0).min(big_lower);
        let regular_upper = (width_cap * 0.65).max(regular_lower);

        let mut base_r = if i == 0 {
            rng.gen_range(inclusive_range(big_lower, big_upper))
        } else {
            rng.gen_range(inclusive_range(regular_lower, regular_upper))
        };

        let mut noise_amp = rng.gen_range(inclusive_range(2.5, 5.5));
        if base_r + noise_amp > width_cap {
            let remaining = (width_cap - base_r).max(1.2);
            noise_amp = remaining.min(5.5);
            if base_r + noise_amp > width_cap {
                base_r = (width_cap - noise_amp).max(8.0);
            }
        }

        let mut attempts = 0;
        let position = loop {
            let cx = rng.gen_range(inclusive_range(-half_width * 0.85, half_width * 0.85));
            let cy = rng.gen_range(inclusive_range(-half_height * 0.85, half_height * 0.85));
            if cx.abs() < base_r * 0.7 && cy.abs() < base_r * 0.7 && attempts < 10 {
                attempts += 1;
                continue;
            }
            break (cx, cy);
        };

        let direction = rng.gen_range(inclusive_range(0.0, TAU));
        let speed = if i == 0 {
            rng.gen_range(inclusive_range(2.6, 4.0))
        } else {
            rng.gen_range(inclusive_range(3.2, 6.0))
        };
        let vx = direction.cos() * speed;
        let vy = direction.sin() * speed;

        let mut axis_ratio = if i == 0 {
            rng.gen_range(inclusive_range(0.35, 1.1))
        } else if rng.next_f64() < 0.65 {
            rng.gen_range(inclusive_range(0.3, 0.85))
        } else {
            rng.gen_range(inclusive_range(0.85, 1.8))
        };
        let max_vertical = (base_r * axis_ratio) + noise_amp;
        if max_vertical > height_cap {
            let allowed_ratio = ((height_cap - noise_amp) / base_r).clamp(0.3, 2.2);
            axis_ratio = allowed_ratio;
        }
        let color = colors[i % colors.len()];
        let noise_freq = rng.gen_range(inclusive_range(0.8, 1.6));
        let seed = rng.gen_range(inclusive_range(0.0, 500.0));
        let wander_amp = if i == 0 {
            rng.gen_range(inclusive_range(2.8, 4.2))
        } else {
            rng.gen_range(inclusive_range(2.4, 5.0))
        };
        let motion_seed = rng.gen_range(inclusive_range(0.0, 1000.0));

        blobs.push(Blob {
            cx: position.0,
            cy: position.1,
            vx,
            vy,
            base_r,
            noise_amp,
            noise_freq,
            axis_ratio,
            color,
            seed,
            wander_amp,
            motion_seed,
        });
    }

    blobs
}
