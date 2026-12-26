# Lively-RS

<div align="center">
  <img src="assets/lively-rs.ico" alt="Lively-RS icon" width="96" />
  <h3>Wallpaper animasi ringan untuk Windows 11</h3>
  <p>Mesin wallpaper desktop native berbasis Rust dengan decoding video melalui Windows Media Foundation dan D3D11.</p>
  <p>
    <a href="https://github.com/GreedLynx/lively-rs/releases/latest"><strong>Unduh versi terbaru</strong></a>
    &nbsp;·&nbsp;
    <a href="#fitur">Fitur</a>
    &nbsp;·&nbsp;
    <a href="#instalasi">Instalasi</a>
    &nbsp;·&nbsp;
    <a href="#konfigurasi">Konfigurasi</a>
  </p>
  <p>
    <img src="https://img.shields.io/github/v/release/GreedLynx/lively-rs?label=rilis" alt="Rilis terbaru" />
    <img src="https://img.shields.io/github/license/GreedLynx/lively-rs" alt="Lisensi" />
    <img src="https://img.shields.io/badge/platform-Windows%2011-0078D4" alt="Windows 11" />
    <img src="https://img.shields.io/badge/built%20with-Rust-orange" alt="Dibuat dengan Rust" />
  </p>
</div>

## Preview

<p align="center">
  <img src="assets/bg.webp" alt="Preview wallpaper bawaan Lively-RS" width="900" />
</p>

*Gambar di atas adalah wallpaper contoh bawaan. Pilih video atau gambar milikmu lewat menu ikon tray **Choose Wallpaper...**.*

## Fitur

| Fitur | Keterangan |
| --- | --- |
| Video dengan akselerasi GPU | Decoding Windows Media Foundation memakai D3D11, dengan fallback ke software decode. |
| FPS otomatis | Kecepatan pemutaran mengikuti metadata FPS video, termasuk 60 dan 59,94 FPS. |
| Mode tampilan | Pilih **Fit**, **Fill**, atau **Stretch** dari menu ikon tray. |
| Shader fallback | Tetap menampilkan wallpaper gambar jika video tidak tersedia atau gagal dibuka. |
| Integrasi desktop Windows | Mendukung auto-hide taskbar, jeda saat aplikasi fullscreen, Aero Peek, dan pemulihan setelah Explorer dimulai ulang. |
| Kontrol ikon tray | Pilih wallpaper, jeda atau lanjutkan, muat ulang konfigurasi, buka folder, atur mulai bersama Windows, atau keluar. |

## Instalasi

1. Unduh [`lively-rs.exe` dari rilis terbaru](https://github.com/GreedLynx/lively-rs/releases/latest).
2. Simpan executable bersama folder `assets` dari repository.
3. Jalankan `lively-rs.exe`. Aplikasi berjalan di desktop dan bisa dikendalikan dari ikon system tray.

Untuk build dari source, gunakan Rust stable dan `windres.exe` dari w64devkit. Atur `$env:WINDRES` jika windres tidak tersedia di `%LOCALAPPDATA%\w64devkit-root\w64devkit\bin`.

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:LOCALAPPDATA\w64devkit-dlltool;$env:PATH"
cargo build --release
```

## Konfigurasi

Salin `config.example.json` sebagai `config.json`, lalu ubah path wallpaper dan opsinya.

```json
{
  "video": "wallpapers/loop.mp4",
  "image": "assets/bg.webp",
  "display_mode": "fill",
  "fps": 30,
  "fire_intensity": 1.0,
  "butterflies": false,
  "twinkle_stars": true,
  "mouse_parallax": false,
  "pause_on_fullscreen": true
}
```

| Mode | Nilai | Hasil |
| --- | --- | --- |
| Fit | `"fit"` | Menampilkan gambar utuh dengan rasio asli. Bagian kosong diisi hitam. |
| Fill | `"fill"` | Memenuhi layar dan memotong sisi seperlunya. |
| Stretch | `"stretch"` | Mengisi layar dengan menyesuaikan lebar dan tinggi secara terpisah. |

Klik kanan ikon tray lalu pilih **Display Mode**. Pilihan disimpan ke `config.json`. Tanpa nilai `display_mode`, video memakai Stretch dan gambar memakai Fill.

## Opsi command line

| Perintah | Fungsi |
| --- | --- |
| `lively-rs.exe` | Menjalankan wallpaper desktop. |
| `lively-rs.exe --windowed` | Menjalankan jendela 1280×720 untuk mencoba renderer. |
| `lively-rs.exe --check` | Memeriksa inisialisasi renderer dan merender dua frame uji. |

> Disarankan menyembunyikan ikon desktop agar wallpaper tampil sesuai lapisan desktop Windows yang digunakan project ini.

## Lisensi

Kode sumber asli project ini dilisensikan di bawah [MIT License](LICENSE). Berkas wallpaper dan aset visual di `assets/` serta `wallpapers/` tidak tercakup oleh lisensi tersebut. Hak penggunaan dan redistribusi aset itu mengikuti lisensi atau izin dari pemilik masing-masing.
