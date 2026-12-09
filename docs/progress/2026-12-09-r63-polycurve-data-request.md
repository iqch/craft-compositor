# Craft Compositor R63 — исправление способа запроса data-only PolyCurve в тестах

## Обнаружено в Windows-журнале R62

`cargo check --workspace --all-targets` завершился успешно. `cargo test --workspace` дошёл до composition-engine: 53 теста, 51 успешно, 2 с ошибкой.

Падали `drawing_outputs_carry_raster_and_structured_channels_together` и `data_only_polycurve_preserves_named_point_without_raster`. Оба теста вызывали `PacketExecutor::request_native_frame` для основного выхода PolyCurve без растрового входа. Внутри API выполняется `native_raster_size`, который по своему контракту возвращает ошибку, если у выхода нет raster. Тесты ошибочно использовали raster-ориентированный API для проверки **отсутствия** raster.

## Исправление

- Обе проверки используют `request_frame` для обычного пакета на заданном кадре и ROI.
- В обеих проверках добавлено подтверждение, что `native_raster_size(curve, 0)` действительно возвращает ошибку.
- Контракт PolyCurve «без raster — только данные» не меняется; другие вычислительные ноды и маршрутизация пакетов не затрагиваются.
- Идентификатор `CRAFT-COMPOSITOR-CORE-R63` обновлён в корневом `REVISION` и `composecraft-runtime::SOURCE_REVISION`.

## Ограничения проверки

Произведена статическая сверка API, точечных изменений и структуры дельты. Cargo и rustc здесь отсутствуют, поэтому результаты тестов R63 ещё не подтверждены. В Windows следует повторить `cargo test --workspace --jobs 8` перед сборкой release. Warning о неиспользуемом `requested` не связан с падением.
