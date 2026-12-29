# ADR-001 — Windows 11 y Rust

Estado: aceptada (requisitos de Alberto; detalles de toolchain propuestos).

Windows 11 como única plataforma. Primer target x86_64-pc-windows-msvc con Rust estable; ARM64 queda fuera del MVP. Rust ofrece control de recursos y acceso a APIs Windows. El coste real dependerá del pipeline y no solo del lenguaje.

Minimizar dependencias y medir antes de acometer microoptimizaciones. No se adopta una política de optimización agresiva de compilación hasta tener benchmarks.
