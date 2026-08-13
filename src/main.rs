#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those holding buffers for the duration of a data transfer."
)]
extern crate alloc;

use core::fmt::Write;
use core::mem::size_of;
use display_interface_spi::SPIInterface;
use embassy_executor::Spawner;
use embedded_graphics::text::renderer::CharacterStyle;
use embedded_graphics::{
    mono_font::{ascii::FONT_10X20, ascii::FONT_6X12, MonoTextStyle},
    pixelcolor::Rgb565,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::Text,
};
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::interrupt::software::SoftwareInterruptControl;
use esp_hal::spi::master::Config as SpiConfig;
use esp_hal::spi::master::Spi;
use esp_hal::spi::Mode as SpiMode;
use esp_hal::time::Rate;
use esp_hal::time::{Duration, Instant};
use esp_hal::timer::timg::TimerGroup;
use esp_println::println;
use ili9341::{DisplaySize240x320, Ili9341, Orientation};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

esp_bootloader_esp_idf::esp_app_desc!();

const MHZ: u32 = 20;
const BAT_PRETO: Rgb565 = Rgb565::BLACK;
const BAT_AMBER: Rgb565 = Rgb565::new(31, 45, 0);
const BAT_CINZA_ESCURO: Rgb565 = Rgb565::new(3, 6, 3);
const BAT_CINZA_CLARO: Rgb565 = Rgb565::new(12, 24, 12);
const BAT_ALERTA: Rgb565 = Rgb565::new(31, 0, 0);

struct Wrapper<'a> {
    buf: &'a mut [u8],
    offset: usize,
}

#[repr(C)]
struct CarPayload {
    pub turbo_press: f32,
    pub water_temp: f32,
}

impl<'a> Write for Wrapper<'a> {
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

#[esp_rtos::main]
async fn main(_spawner: Spawner) -> ! {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_alloc::heap_allocator!(size: 72 * 1024);

    let sw_int = SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    esp_rtos::start(timg0.timer0, sw_int.software_interrupt0);

    let wifi = peripherals.WIFI;
    let controller = esp_radio::wifi::WifiController::new(wifi, Default::default()).unwrap();
    let mut esp_now = controller.esp_now();
    esp_now.set_channel(11).unwrap();
    println!("esp-now version {}", esp_now.version().unwrap());

    let spi = Spi::new(
        peripherals.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(MHZ))
            .with_mode(SpiMode::_0),
    )
    .unwrap()
    .with_sck(peripherals.GPIO18)
    .with_mosi(peripherals.GPIO23);

    let cs = Output::new(peripherals.GPIO15, Level::Low, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO2, Level::Low, OutputConfig::default());
    let reset = Output::new(peripherals.GPIO4, Level::Low, OutputConfig::default());

    let spi_dev = ExclusiveDevice::new_no_delay(spi, cs).unwrap();
    let interface = SPIInterface::new(spi_dev, dc);
    let mut display = Ili9341::new(
        interface,
        reset,
        &mut Delay::new(),
        Orientation::Portrait,
        DisplaySize240x320,
    )
    .unwrap();

    display.clear(BAT_PRETO).unwrap();

    let borda_militar = PrimitiveStyle::with_stroke(BAT_CINZA_CLARO, 2);
    let grade_fundo = PrimitiveStyle::with_stroke(BAT_CINZA_ESCURO, 1);

    Rectangle::new(Point::new(4, 4), Size::new(232, 312))
        .into_styled(borda_militar)
        .draw(&mut display)
        .unwrap();

    Rectangle::new(Point::new(8, 8), Size::new(224, 304))
        .into_styled(grade_fundo)
        .draw(&mut display)
        .unwrap();

    Line::new(Point::new(8, 135), Point::new(232, 135))
        .into_styled(borda_militar)
        .draw(&mut display)
        .unwrap();

    Line::new(Point::new(8, 138), Point::new(232, 138))
        .into_styled(grade_fundo)
        .draw(&mut display)
        .unwrap();

    Line::new(Point::new(8, 265), Point::new(232, 265))
        .into_styled(borda_militar)
        .draw(&mut display)
        .unwrap();

    let txt_label = MonoTextStyle::new(&FONT_6X12, BAT_AMBER);

    Text::new("SYSTEM: WAYNE_NET V1.0", Point::new(15, 23), txt_label)
        .draw(&mut display)
        .unwrap();

    Text::new("TELEMETRY ENGINE_THP", Point::new(15, 50), txt_label)
        .draw(&mut display)
        .unwrap();

    Text::new("BOOST PRESSURE", Point::new(15, 65), txt_label)
        .draw(&mut display)
        .unwrap();

    Text::new("CORE TEMP", Point::new(15, 160), txt_label)
        .draw(&mut display)
        .unwrap();

    Text::new("STATUS: ACTIVE // CAN_OK", Point::new(15, 285), txt_label)
        .draw(&mut display)
        .unwrap();

    let mut turbo_pression: f32 = 0.0;
    let mut temp_water: f32 = 0.0;

    let mut buf_turbo = [0u8; 32];
    let mut buf_temp = [0u8; 32];

    loop {
        buf_temp.fill(0);
        buf_turbo.fill(0);

        let resp = esp_now.receive_async().await;
        let bytes = resp.data();

        if bytes.len() == size_of::<CarPayload>() {
            let ptr = bytes.as_ptr() as *const CarPayload;
            unsafe {
                let payload: CarPayload = ptr.read_unaligned();
                turbo_pression = payload.turbo_press;
                temp_water = payload.water_temp;
            }
        }

        let cor_dinamica = if turbo_pression > 1.1_f32 {
            BAT_ALERTA
        } else {
            BAT_AMBER
        };
        let estilo_bloco = PrimitiveStyle::with_fill(cor_dinamica);
        let estilo_apagar = PrimitiveStyle::with_fill(BAT_PRETO);

        let mut txt_turbo_antiflicker = MonoTextStyle::new(&FONT_10X20, cor_dinamica);
        txt_turbo_antiflicker.set_background_color(Some(BAT_PRETO));

        let mut txt_temp_antiflicker = MonoTextStyle::new(&FONT_10X20, BAT_AMBER);
        txt_temp_antiflicker.set_background_color(Some(BAT_PRETO));

        let num_blocos_ativos = ((turbo_pression / 1.4_f32) * 10.0_f32) as i32;
        for i in 0..10 {
            let x_pos = 15 + (i * 21);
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
                Rectangle::new(Point::new(x_pos, 75), Size::new(16, 12))
                    .into_styled(grade_fundo)
                    .draw(&mut display)
                    .unwrap();
            }
        }

        // ----------------------------------------------------
        // VALORES DIGITAIS NUMÉRICOS (Lógica de Inteiros no_std)
        // ----------------------------------------------------

        // 1. Processamento e Escrita do Turbo
        let turbo_inteiro = turbo_pression as i32;
        let turbo_fracao = ((turbo_pression - turbo_inteiro as f32) * 100.0_f32).abs() as i32;

        let mut wrapper_turbo = Wrapper {
            buf: &mut buf_turbo,
            offset: 0,
        };
        write!(
            &mut wrapper_turbo,
            "{}.{:02} BAR",
            turbo_inteiro, turbo_fracao
        )
        .unwrap();

        let str_turbo =
            core::str::from_utf8(&wrapper_turbo.buf[..wrapper_turbo.offset]).unwrap_or("0.00 BAR");
        Text::new(str_turbo, Point::new(15, 115), txt_turbo_antiflicker)
            .draw(&mut display)
            .unwrap();

        // 2. Processamento e Escrita da Temperatura
        let temp_inteira = temp_water as i32;
        let temp_fracao = ((temp_water - temp_inteira as f32) * 10.0_f32).abs() as i32;

        let mut wrapper_temp = Wrapper {
            buf: &mut buf_temp,
            offset: 0,
        };
        write!(&mut wrapper_temp, "{}.{} .C", temp_inteira, temp_fracao).unwrap();

        let str_temp =
            core::str::from_utf8(&wrapper_temp.buf[..wrapper_temp.offset]).unwrap_or("0.0 .C");
        Text::new(str_temp, Point::new(15, 195), txt_temp_antiflicker)
            .draw(&mut display)
            .unwrap();

        let delay_start = Instant::now();
        while delay_start.elapsed() < Duration::from_millis(60) {}
    }
}
