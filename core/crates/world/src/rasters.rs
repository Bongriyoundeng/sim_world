//! 맵 패키지 격자 읽기: terrain.png(16비트 높이), landcover.png(8비트 RGB 토지 피복).
//! 격자는 행 0 = 북쪽, 열 0 = 서쪽 (schema/map-package/README.md).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// 셀 값 격자 (행 우선).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grid<T> {
    pub rows: u32,
    pub cols: u32,
    pub values: Vec<T>,
}

impl<T: Copy> Grid<T> {
    pub fn get(&self, row: u32, col: u32) -> T {
        self.values[(row * self.cols + col) as usize]
    }
}

/// 토지 피복 비율 (0~1).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LandCover {
    pub impervious: Grid<f32>,
    pub canopy: Grid<f32>,
    pub water: Grid<f32>,
    /// 투수성 포장 비율 (정책 #41로만 생김, 파일에는 없음). 불투수와 겹치지 않는다
    pub permeable: Grid<f32>,
}

impl LandCover {
    /// 모든 비율이 0인 rows × cols 토지 피복.
    pub fn empty(rows: u32, cols: u32) -> Self {
        let g = || Grid {
            rows,
            cols,
            values: vec![0.0; (rows * cols) as usize],
        };
        Self {
            impervious: g(),
            canopy: g(),
            water: g(),
            permeable: g(),
        }
    }
}

impl<T: Copy> Grid<T> {
    pub fn set(&mut self, row: u32, col: u32, v: T) {
        self.values[(row * self.cols + col) as usize] = v;
    }
}

fn decode(path: &Path) -> Result<(png::OutputInfo, Vec<u8>), String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let decoder = png::Decoder::new(BufReader::new(file));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    buf.truncate(info.buffer_size());
    Ok((info, buf))
}

/// landcover.png (8비트 RGB: R 불투수, G 녹지·수관, B 수면, 값 / scale = 비율).
pub fn load_landcover(path: &Path, scale: f64) -> Result<LandCover, String> {
    let (info, buf) = decode(path)?;
    if info.color_type != png::ColorType::Rgb || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "{}: 8비트 RGB가 아님 ({:?} {:?})",
            path.display(),
            info.color_type,
            info.bit_depth
        ));
    }
    let n = (info.width * info.height) as usize;
    let ch = |k: usize| Grid {
        rows: info.height,
        cols: info.width,
        values: (0..n)
            .map(|i| (buf[i * 3 + k] as f64 / scale) as f32)
            .collect(),
    };
    Ok(LandCover {
        impervious: ch(0),
        canopy: ch(1),
        water: ch(2),
        permeable: Grid {
            rows: info.height,
            cols: info.width,
            values: vec![0.0; n],
        },
    })
}

/// terrain.png (16비트 그레이스케일) → 고도 (m).
pub fn load_terrain(path: &Path, min_m: f64, max_m: f64) -> Result<Grid<f32>, String> {
    let (info, buf) = decode(path)?;
    if info.color_type != png::ColorType::Grayscale || info.bit_depth != png::BitDepth::Sixteen {
        return Err(format!("{}: 16비트 그레이스케일이 아님", path.display()));
    }
    let n = (info.width * info.height) as usize;
    let values = (0..n)
        .map(|i| {
            let v = u16::from_be_bytes([buf[i * 2], buf[i * 2 + 1]]) as f64;
            (min_m + v / 65535.0 * (max_m - min_m)) as f32
        })
        .collect();
    Ok(Grid {
        rows: info.height,
        cols: info.width,
        values,
    })
}
