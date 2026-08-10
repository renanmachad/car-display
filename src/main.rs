#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those holding buffers for the duration of a data transfer."
)]

use esp_hal::clock::CpuClock;
use esp_hal::main;
use esp_hal::time::{Duration, Instant};
use esp_println::println;

// Ferramentas gráficas avançadas do Embedded Graphics
use embedded_graphics::{
    mono_font::{ascii::FONT_6X12, ascii::FONT_10X20, MonoTextStyle},
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle, Line},
    text::Text,
};

// Conectores SPI da sua placa base
use display_interface_spi::SPIInterface;
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::delay::Delay;
use esp_hal::spi::master::Config as SpiConfig;
use esp_hal::spi::master::Spi;
use esp_hal::spi::Mode as SpiMode;
use esp_hal::time::Rate;
use ili9341::{DisplaySize240x320, Ili9341, Orientation};
use esp_hal::gpio::{Level, Output, OutputConfig};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

esp_bootloader_esp_idf::esp_app_desc!();

const MHZ: u32 = 20;

// Paleta Wayne Enterprises Premium
const BAT_PRETO: Rgb565 = Rgb565::BLACK;
const BAT_AMBER: Rgb565 = Rgb565::new(31, 45, 0);   // Laranja Neon Militar fosco
const BAT_CINZA_ESCURO: Rgb565 = Rgb565::new(3, 6, 3); // Grades de fundo sutis
const BAT_CINZA_CLARO: Rgb565 = Rgb565::new(12, 24, 12); // Bordas metálicas
const BAT_ALERTA: Rgb565 = Rgb565::new(31, 0, 0);   // Vermelho Puro para corte de giro

struct Wrapper<'a> {
    buf: &'a mut [u8],
    offset: usize,
}

impl<'a> core::fmt::Write for Wrapper<'a> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let remainder = &mut self.buf[self.offset..];
        if remainder.len() < bytes.len() {
            return Err(core::fmt::Error);
        }
        remainder[..bytes.len()].copy_from_slice(bytes);
        self.offset += bytes.len();
        Ok(())
    }
}

#[main]
fn main() -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    let spi = Spi::new(
        peripherals.SPI2,
        SpiConfig::default().with_frequency(Rate::from_mhz(MHZ)).with_mode(SpiMode::_0),
    )
        .unwrap()
        .with_sck(peripherals.GPIO18)
        .with_mosi(peripherals.GPIO23);

    let cs = Output::new(peripherals.GPIO15, Level::Low, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO2, Level::Low, OutputConfig::default());
    let reset = Output::new(peripherals.GPIO4, Level::Low, OutputConfig::default());

    let spi_dev = ExclusiveDevice::new_no_delay(spi, cs).unwrap();
    let interface = SPIInterface::new(spi_dev, dc);

    let mut display = Ili9341::new(interface, reset, &mut Delay::new(), Orientation::Portrait, DisplaySize240x320).unwrap();

    display.clear(BAT_PRETO).unwrap();

    // ----------------------------------------------------
    // DESIGN MOLDURA PREMIUM (Estilo HUD de Caça / Batmóvel)
    // ----------------------------------------------------
    let borda_militar = PrimitiveStyle::with_stroke(BAT_CINZA_CLARO, 2);
    let grade_fundo = PrimitiveStyle::with_stroke(BAT_CINZA_ESCURO, 1);

    // Moldura principal dupla externa
    Rectangle::new(Point::new(4, 4), Size::new(232, 312)).into_styled(borda_militar).draw(&mut display).unwrap();
    Rectangle::new(Point::new(8, 8), Size::new(224, 304)).into_styled(grade_fundo).draw(&mut display).unwrap();

    // Divisores de seção em Linha Dupla
    Line::new(Point::new(8, 135), Point::new(232, 135)).into_styled(borda_militar).draw(&mut display).unwrap();
    Line::new(Point::new(8, 138), Point::new(232, 138)).into_styled(grade_fundo).draw(&mut display).unwrap();

    Line::new(Point::new(8, 265), Point::new(232, 265)).into_styled(borda_militar).draw(&mut display).unwrap();

    // Fontes de rótulos táticos (Menores e mais limpas)
    let txt_label = MonoTextStyle::new(&FONT_6X12, BAT_AMBER);
    let txt_valores = MonoTextStyle::new(&FONT_10X20, BAT_AMBER);

    Text::new("SYSTEM: WAYNE_NET V1.0", Point::new(15, 23), txt_label).draw(&mut display).unwrap();
    Text::new("TELEMETRY ENGINE_THP", Point::new(15, 50), txt_label).draw(&mut display).unwrap();
    Text::new("BOOST PRESSURE", Point::new(15, 65), txt_label).draw(&mut display).unwrap();
    Text::new("CORE TEMP", Point::new(15, 160), txt_label).draw(&mut display).unwrap();
    Text::new("STATUS: ACTIVE // CAN_OK", Point::new(15, 285), txt_label).draw(&mut display).unwrap();

    let mut turbo_pression: f32 = 0.0_f32;
    let mut temp_water: i32 = 75;
    let mut gas = true;

    let mut buf_turbo = [0u8; 16];
    let mut buf_temp = [0u8; 16];

    loop {
        if gas {
            turbo_pression += 0.06_f32;
            if temp_water < 90 { temp_water += 1; }
            if turbo_pression > 1.35_f32 { gas = false; }
        } else {
            turbo_pression -= 0.10_f32;
            if turbo_pression <= 0.0_f32 { turbo_pression = 0.0_f32; gas = true; }
        }

        // ----------------------------------------------------
        // DESIGN INTERATIVO: Barra Progressiva por Segmentos (Tech)
        // ----------------------------------------------------
        let cor_dinamica = if turbo_pression > 1.1_f32 { BAT_ALERTA } else { BAT_AMBER };
        let estilo_bloco = PrimitiveStyle::with_fill(cor_dinamica);
        let estilo_apagar = PrimitiveStyle::with_fill(BAT_PRETO);

        // Renderiza 10 blocos horizontais (estilo barra de equalizador digital)
        let num_blocos_ativos = ((turbo_pression / 1.4_f32) * 10.0_f32) as i32;

        for i in 0..10 {
            let x_pos = 15 + (i * 21); // Espaçamento rígido de 21 pixels por bloco
            if i < num_blocos_ativos {
                Rectangle::new(Point::new(x_pos, 75), Size::new(16, 12))
                    .into_styled(estilo_bloco)
                    .draw(&mut display)
                    .unwrap();
            } else {
                Rectangle::new(Point::new(x_pos, 75), Size::new(16, 12))
                    .into_styled(estilo_apagar)
                    .draw(&mut display)
                    .unwrap();
                // Desenha apenas um contorno cinza para o bloco vazio ficar visível
                Rectangle::new(Point::new(x_pos, 75), Size::new(16, 12))
                    .into_styled(grade_fundo)
                    .draw(&mut display)
                    .unwrap();
            }
        }

        // ----------------------------------------------------
        // VALORES DIGITAIS NUMÉRICOS
        // ----------------------------------------------------
        // Valor do Turbo
        Rectangle::new(Point::new(15, 95), Size::new(140, 25)).into_styled(estilo_apagar).draw(&mut display).unwrap();
        let mut wrapper_turbo = Wrapper { buf: &mut buf_turbo, offset: 0 };
        use core::fmt::Write;
        write!(&mut wrapper_turbo, "{:.2} BAR", turbo_pression).unwrap();
        let str_turbo = core::str::from_utf8(&wrapper_turbo.buf[..wrapper_turbo.offset]).unwrap_or("0.00 BAR");
        Text::new(str_turbo, Point::new(15, 115), MonoTextStyle::new(&FONT_10X20, cor_dinamica)).draw(&mut display).unwrap();

        // Valor da Temperatura
        Rectangle::new(Point::new(15, 175), Size::new(140, 25)).into_styled(estilo_apagar).draw(&mut display).unwrap();
        let mut wrapper_temp = Wrapper { buf: &mut buf_temp, offset: 0 };
        write!(&mut wrapper_temp, "{} .C", temp_water).unwrap();
        let str_temp = core::str::from_utf8(&wrapper_temp.buf[..wrapper_temp.offset]).unwrap_or("00 .C");
        Text::new(str_temp, Point::new(15, 195), txt_valores).draw(&mut display).unwrap();

        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(60) {}
    }
}
