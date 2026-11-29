# 라이선스 정책

| 대상 | 라이선스 |
| --- | --- |
| 코드 (`core/`, `gis/`, `ai/`, `client/` 스크립트, `tools/`) | GPL-3.0-or-later |
| 아트 에셋 (`art/`), 문서 (`docs/`) | CC BY-SA 4.0 |
| 맵 데이터 (`maps/`) | ODbL 1.0 |

## 의존성 호환

- Godot Engine: MIT — GPL-3.0과 함께 사용 가능
- PyO3, godot-rust(gdext): MIT/Apache-2.0 — 호환
- bincode, flate2: MIT/Apache-2.0 — 호환
- 새 의존성은 GPL-3.0과 호환되는 라이선스만 씁니다 (MIT, BSD, Apache-2.0, LGPL, MPL-2.0 등).

## 알려진 제약

GPL-3.0은 콘솔 플랫폼 배포와 맞지 않습니다. 결정 배경은 [ADR 0001](../adr/0001-license.md)을 보세요.
