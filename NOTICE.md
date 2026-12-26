# Атрибуция

Часть логики кистей и градиентов в `src/fx.rs` адаптирована (не скопирована построчно —
идеи и параметры перенесены под движок этого проекта) из проекта **photocraft**
(https://github.com/storytold/photocraft), распространяемого под лицензией `MIT OR Apache-2.0`.

Копирайт: (c) ArtCraft Team and the PhotoCraft contributors.

Конкретно позаимствовано/адаптировано:
- Таблица жёсткости наконечника и спад отпечатка (ядро + гауссово плечо) — `crates/paint/src/lib.rs`
  (`TIP_SHAPE`, `tip_shape`, `tip_falloff`) — было и раньше в этом проекте.
- Состав и параметры пака встроенных кистей (категории General/Dry Media/Wet Media/Special Effects,
  ~30 именованных пресетов) — адаптированы по духу с `crates/paint/src/presets.rs`.
- Процедурная (без файлов-образов) зернистость наконечника Texture — по духу с
  `crates/paint/src/procedural.rs`.
- Стили градиента (linear/radial/reflected/angle/diamond), полутон между стопами и лёгкий дизеринг —
  по духу с `crates/compose/src/gradient_fill.rs` и `crates/compose/src/effects/paint.rs`
  (`GradientMapping`, `midpoint_remap`, `dither`).

Полный текст лицензий MIT и Apache-2.0 можно найти в репозитории photocraft
(файлы `LICENSE-MIT`, `LICENSE-APACHE`).
