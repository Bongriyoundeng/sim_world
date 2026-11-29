# 로드맵

## 0단계 (1~2개월): 동네를 화면에 띄우기

- [x] 라이선스, 레포 구조 확정
- [x] 맵 패키지 v0 스키마
- [x] `gis/`: 샘플 동네 → 맵 패키지 변환 (#1·#2·#3)
- [x] `core/`: 맵 패키지 읽기, 도로 그래프 (#4)
- [x] `core/crates/py`: Python에서 코어 호출 (#8)
- [x] `client/`: 지형·도로·건물 표시 (#9)
- [x] CI: 폴더별 빌드·테스트, 스키마·출처 검사

완료 기준: 샘플 동네가 Godot 화면에 보이는 캡처 — [완료](images/pyeongtaek-station-map-view.png) (2026-11-27)

## 1단계 (3~4개월): 도로·구역·차량 데모

동네 한 곳에서 도로 건설, 구역 지정, 차량 이동이 되는 데모. 데모 GIF로 기여자를 모집합니다.

작업 목록: [design/phase1-backlog.md](design/phase1-backlog.md) — 이슈 #1~#14 모두 완료 (2026-11-27). 데모 GIF: [images/demo.gif](images/demo.gif). 밸런스와 남은 가정: [design/balance.md](design/balance.md)

## 2단계: 인구·경제·기후·AI 보좌관

작업 목록: [design/phase2-backlog.md](design/phase2-backlog.md) (2026-11-28 계획)

- 인구·경제, 재정 지표
- 기후 변화: 폭염·집중호우 침수 격자 모델과 기후 정책 ([design/climate.md](design/climate.md), [ADR 0003](adr/0003-climate-system.md))
- AI 보좌관 브리핑

## 3단계: 직접 해 볼 수 있는 게임

작업 목록: [design/phase3-backlog.md](design/phase3-backlog.md) (2026-11-29 계획, 이슈 #77~#87). 완료 기준은 모든 이슈에서 **실제 게임 화면 스크린샷**입니다.

- 시작부터 살아 있는 동네, 상시 정보 막대(인구·예산·만족도·탄소)
- 시민 만족도·탄소 지표, 시민 목소리 피드
- 정책 메뉴와 정책을 바꾸면 화면에서 바로 보이는 변화
- 메뉴·저장/불러오기, 계절 목표

## 4단계 이후

- LLM 페르소나 확대, 모드 지원(해수면 상승 등 추가 위험)
- 지역 연결: 각자 자기 동네를 돌리고 계절마다 이웃 동네와 통근·화물·무역·인구 이동·하천 흐름을 주고받는 비동기 연결 ([design/region-link.md](design/region-link.md), [ADR 0006](adr/0006-region-link.md))

지역 연결을 위해 지금부터 지키는 것: 코어의 경계 포트(혼자 할 때는 가상 이웃이 채움)와 플랫폼 간 결정론.
