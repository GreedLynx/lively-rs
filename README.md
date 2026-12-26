# lively-rs

Engine wallpaper desktop animasi berbasis Rust yang sangat ringan untuk Windows 11 (25H2 / 26H2), dirancang sebagai alternatif minimal untuk Lively Wallpaper / Wallpaper Engine (~3 MB `.exe`, ~0% CPU rata-rata, ~32 MB RAM saat startup).

## Fitur Utama

- **Hardware Video Decode**: Menggunakan Windows Media Foundation (`IMFSourceReader`) dengan akselerasi GPU D3D11 (`IMFDXGIDeviceManager`) dan fallback otomatis ke software decode bila diperlukan.
- **FPS video otomatis**: Interval frame mengikuti metadata FPS video (termasuk 60 fps dan 59,94 fps). `fps` di konfigurasi menjadi cadangan jika metadata tidak tersedia dan tetap mengatur mode shader.
- **Shader Fallback**: Menggunakan `wgpu` (DX12) untuk menampilkan gambar statis/beranimasi (`assets/bg.webp` + `assets/motion_mask.png`) jika tidak ada video yang aktif.
- **Ramah Windows 11**: Mendukung auto-hide taskbar, Aero Peek / taskbar thumbnail preview (`DWMWA_EXCLUDED_FROM_PEEK`), auto-pause saat ada aplikasi fullscreen, dan auto-recovery saat `explorer.exe` restart.
- **System Tray Menu**: `Choose Wallpaper...`, `Pause`/`Resume`, `Reload Config`, `Open Folder`, `Start with Windows`, dan `Exit`.

## Struktur Folder

```text
lively-rs/
├── assets/               # Aset gambar & motion mask bawaan untuk mode shader
├── wallpapers/           # Folder lokal untuk file video wallpaper (di-gitignore kecuali .gitkeep)
├── src/                  # Source code Rust
├── config.example.json   # Contoh template konfigurasi
├── config.json           # Konfigurasi lokal (di-gitignore)
├── Cargo.toml
└── Cargo.lock
```

## Konfigurasi

Salin `config.example.json` menjadi `config.json` lalu sesuaikan path wallpaper atau pengaturannya:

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

### Mode tampilan

Klik kanan ikon tray lalu pilih **Display Mode**. Pilihan berlaku untuk video dan gambar, serta tersimpan di `config.json`. Jika mengedit file secara manual, pilih **Reload Config**.

| Mode | Nilai `display_mode` | Tampilan |
| --- | --- | --- |
| Fit | `"fit"` | Menampilkan seluruh wallpaper dengan proporsi asli. Ruang kosong di sisi atau atas dan bawah berwarna hitam. |
| Fill | `"fill"` | Memenuhi layar dengan proporsi asli dan memotong tepi secara merata bila perlu. |
| Stretch | `"stretch"` | Menyesuaikan lebar dan tinggi secara terpisah sehingga wallpaper bisa terlihat melebar atau memanjang. |

Jika `display_mode` belum diatur, video memakai Stretch dan gambar memakai Fill.

## Build & Menjalankan

Untuk menyematkan ikon aplikasi, build memakai `windres.exe` dari w64devkit di `%LOCALAPPDATA%\w64devkit-root\w64devkit\bin` atau dari PATH. Jika lokasinya berbeda, atur `$env:WINDRES` ke path lengkap `windres.exe` tanpa menambahkan folder bin w64devkit ke PATH.

```powershell
cargo build --release
Copy-Item "target\release\lively-rs.exe" ".\lively-rs.exe" -Force
```

Opsi CLI yang tersedia:
- `.\lively-rs.exe` — Menjalankan wallpaper di latar belakang desktop dengan ikon system tray.
- `.\lively-rs.exe --windowed` — Menjalankan dalam mode jendela biasa (1280×720) untuk pengujian.
- `.\lively-rs.exe --check` — Memverifikasi inisialisasi renderer dan merender 2 frame uji lalu keluar.

## Catatan Windows 11

- Wallpaper berjalan sebagai window top-level `HWND_BOTTOM` yang di-attach ke `Progman`, sehingga kompatibel dengan auto-hide taskbar dan preview taskbar.
- Untuk pengalaman terbaik, ikon desktop disarankan tetap disembunyikan.
