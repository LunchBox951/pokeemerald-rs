//! The Route 119 and Route 123 weather cycles: for each route, the four
//! weather values its cycle steps through.
//!
//! Source: `sWeatherCycleRoute119` and `sWeatherCycleRoute123` in
//! `src/field_weather_effect.c` (`:2579-2594`, read at `:2616-2617`), each
//! `WEATHER_CYCLE_LENGTH` (`:2579`) entries long and indexed by the stage.
//!
//! Data only: the stage counter, its daily advance, the translation of
//! `WEATHER_ROUTE119_CYCLE` and `WEATHER_ROUTE123_CYCLE` into a concrete
//! weather, and weather rendering are not ported here. A stage outside the
//! cycle is refused rather than wrapped or clamped.

use std::error::Error;
use std::fmt;

use crate::map_headers::Weather;

/// The number of stages in each weather cycle (`WEATHER_CYCLE_LENGTH`).
pub const WEATHER_CYCLE_LENGTH: usize = 4;

/// A route whose weather steps through a cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeatherCycle {
    /// Route 119 (`sWeatherCycleRoute119`).
    Route119,
    /// Route 123 (`sWeatherCycleRoute123`).
    Route123,
}

/// A failed lookup in a weather cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherCycleError {
    /// The stage is not below [`WEATHER_CYCLE_LENGTH`].
    InvalidStage(usize),
}

impl fmt::Display for WeatherCycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStage(stage) => write!(
                f,
                "weather cycle stage `{stage}` is out of range (there are \
                 {WEATHER_CYCLE_LENGTH})"
            ),
        }
    }
}

impl Error for WeatherCycleError {}

/// Route 119's stages, in cycle order.
const ROUTE_119: [Weather; WEATHER_CYCLE_LENGTH] = [
    Weather::Sunny,
    Weather::Rain,
    Weather::RainThunderstorm,
    Weather::Rain,
];

/// Route 123's stages, in cycle order.
const ROUTE_123: [Weather; WEATHER_CYCLE_LENGTH] = [
    Weather::Sunny,
    Weather::Sunny,
    Weather::Rain,
    Weather::Sunny,
];

/// Returns the weather of a cycle at a stage, `0` for the first stage
/// through `3` for the last.
///
/// # Errors
///
/// Returns [`WeatherCycleError::InvalidStage`] when `stage` is not below
/// [`WEATHER_CYCLE_LENGTH`].
pub fn weather_cycle_stage(
    cycle: WeatherCycle,
    stage: usize,
) -> Result<Weather, WeatherCycleError> {
    let stages = match cycle {
        WeatherCycle::Route119 => &ROUTE_119,
        WeatherCycle::Route123 => &ROUTE_123,
    };
    stages
        .get(stage)
        .copied()
        .ok_or(WeatherCycleError::InvalidStage(stage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stages(cycle: WeatherCycle) -> Vec<Weather> {
        (0..WEATHER_CYCLE_LENGTH)
            .map(|stage| weather_cycle_stage(cycle, stage).expect("stage is in range"))
            .collect()
    }

    #[test]
    fn route_119_runs_sunny_rain_thunderstorm_rain() {
        assert_eq!(WEATHER_CYCLE_LENGTH, 4);
        assert_eq!(
            stages(WeatherCycle::Route119),
            [
                Weather::Sunny,
                Weather::Rain,
                Weather::RainThunderstorm,
                Weather::Rain
            ]
        );
    }

    #[test]
    fn route_123_runs_sunny_sunny_rain_sunny() {
        assert_eq!(
            stages(WeatherCycle::Route123),
            [
                Weather::Sunny,
                Weather::Sunny,
                Weather::Rain,
                Weather::Sunny
            ]
        );
    }

    #[test]
    fn a_stage_outside_the_cycle_is_refused() {
        for cycle in [WeatherCycle::Route119, WeatherCycle::Route123] {
            for stage in [4, 5, 8, 255, usize::MAX] {
                assert_eq!(
                    weather_cycle_stage(cycle, stage),
                    Err(WeatherCycleError::InvalidStage(stage))
                );
            }
        }
    }

    #[test]
    fn the_error_names_the_offending_stage() {
        assert_eq!(
            WeatherCycleError::InvalidStage(4).to_string(),
            "weather cycle stage `4` is out of range (there are 4)"
        );
    }

    /// Reads a file of the pinned upstream checkout.
    fn upstream_file(relative: &str) -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(std::path::Path::parent)
            .expect("crate sits two levels below the workspace root")
            .join("pokeemerald");
        std::fs::read_to_string(root.join(relative)).unwrap_or_else(|error| {
            panic!("cannot read pokeemerald/{relative}: {error}; run ./init.sh")
        })
    }

    /// The `WEATHER_*` ids, by name, from the upstream header.
    fn weather_ids() -> std::collections::HashMap<String, u8> {
        upstream_file("include/constants/weather.h")
            .lines()
            .filter_map(|line| {
                let mut words = line.split_whitespace();
                (words.next()? == "#define").then_some(())?;
                let name = words.next()?;
                name.starts_with("WEATHER_").then_some(())?;
                Some((name.to_owned(), words.next()?.parse().ok()?))
            })
            .collect()
    }

    fn parse_cycle(
        source: &str,
        symbol: &str,
        ids: &std::collections::HashMap<String, u8>,
    ) -> Vec<u8> {
        let declaration = format!("{symbol}[WEATHER_CYCLE_LENGTH]");
        let start = source
            .find(&declaration)
            .unwrap_or_else(|| panic!("`{declaration}` not found"));
        let body = &source[start..];
        let open = body.find('{').expect("initializer opens") + 1;
        let close = body.find("};").expect("initializer closes");
        body[open..close]
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| ids[name])
            .collect()
    }

    #[test]
    #[ignore = "reads the pinned upstream checkout; run ./init.sh first"]
    fn both_cycles_match_upstream() {
        let source = upstream_file("src/field_weather_effect.c");
        assert!(source.contains("#define WEATHER_CYCLE_LENGTH  4"));
        let ids = weather_ids();
        for (cycle, symbol) in [
            (WeatherCycle::Route119, "sWeatherCycleRoute119"),
            (WeatherCycle::Route123, "sWeatherCycleRoute123"),
        ] {
            let expected: Vec<u8> = stages(cycle).iter().map(|weather| weather.id()).collect();
            assert_eq!(parse_cycle(&source, symbol, &ids), expected, "{symbol}");
        }
    }
}
