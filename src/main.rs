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
    text::{Line, Text},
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
    let mut rng = LcgRng::from_entropy();
    let bounds = canvas_extent(initial_area);
    let approx = ((bounds.0 * bounds.1) / 260.0).round() as usize;
    let blob_count = approx.max(8).min(18);
    let mut blobs = make_blobs(bounds, blob_count, &mut rng);

    let perlin = Perlin::new(0);
    let mut last_frame = Instant::now();
    let frame_duration = Duration::from_millis(1000 / FPS);
    let app_start = Instant::now();

    loop {
        let now = Instant::now();
        let dt = now.duration_since(last_frame).as_secs_f64();
        last_frame = now;

        let bounds = canvas_extent(terminal.size()?);
        let elapsed = app_start.elapsed().as_secs_f64();
        for blob in blobs.iter_mut() {
            blob.step(dt, bounds, elapsed, &perlin);
        }

        terminal.draw(|f| draw_ui(f, &blobs, &perlin, elapsed))?;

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

fn draw_ui(f: &mut Frame, blobs: &[Blob], perlin: &Perlin, time: f64) {
    let size = f.size();
    let (half_width, half_height) = canvas_extent(size);

    let canvas = Canvas::default()
        .block(
            ratatui::widgets::Block::default()
                .title("Blob Animation")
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
                            blob.seed + dx * 0.15,
                            blob.seed * 0.5 + dy * 0.15,
                            time * 0.3,
                        ]);
                        let texture_component = (tex + 1.0) * 0.5;
                        let intensity =
                            (normalized * 0.7 + texture_component * 0.3).clamp(0.0, 1.0);
                        let mut idx = (intensity * (SHADING_CHARS.len().saturating_sub(1) as f64))
                            .round() as usize;
                        idx = idx.min(SHADING_CHARS.len() - 1);
                        let symbol = SHADING_CHARS[idx];

                        let line = Line::styled(symbol.to_string(), color_style);
                        ctx.print(fx, fy, line);
                    }
                }
            }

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
        });

    f.render_widget(canvas, size);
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
