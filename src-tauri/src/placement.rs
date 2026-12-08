use crate::domain::{CarPlacementRule, PlacementPreset};

#[derive(Clone, Copy)]
enum PositionFilter {
    Exact(i32),
    Periodic { every: i32, offset: i32 },
}

impl PositionFilter {
    fn parse(token: &str) -> Result<Self, String> {
        let error = || format!("Invalid car placement expression: {token}");
        if let Some(rest) = token.strip_prefix('%') {
            let split_at = rest
                .char_indices()
                .skip(1)
                .find(|(_, ch)| matches!(ch, '+' | '-'))
                .map(|(index, _)| index);
            let (divisor, suffix) = split_at.map_or((rest, ""), |index| rest.split_at(index));
            let every = divisor
                .parse::<i32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(error)?;
            let offset = if suffix.is_empty() {
                0
            } else {
                suffix
                    .strip_prefix('+')
                    .unwrap_or(suffix)
                    .parse::<i32>()
                    .map_err(|_| error())?
            };
            Ok(Self::Periodic { every, offset })
        } else {
            let position = token
                .parse::<i32>()
                .ok()
                .filter(|n| *n != 0)
                .ok_or_else(error)?;
            Ok(Self::Exact(position))
        }
    }

    fn expression(self) -> String {
        match self {
            Self::Exact(position) => position.to_string(),
            Self::Periodic { every, offset: 0 } => format!("%{every}"),
            // The game splits on '+', including for negative offsets.
            Self::Periodic { every, offset } => format!("%{every}+{offset}"),
        }
    }

    fn strength(self, position: i64, count: i64) -> u8 {
        match self {
            Self::Exact(value) => {
                let value = i64::from(value);
                let target = if value < 0 { count + value + 1 } else { value };
                if position == target {
                    3
                } else {
                    0
                }
            }
            Self::Periodic { every, offset } => {
                if (position + i64::from(offset)) % i64::from(every) == 0 {
                    2
                } else {
                    0
                }
            }
        }
    }
}

pub(crate) struct PlacementFilters {
    whitelist: Vec<PositionFilter>,
    blacklist: Vec<PositionFilter>,
}

impl PlacementFilters {
    fn parse(rule: &CarPlacementRule, allow_incomplete: bool) -> Result<Self, String> {
        use PositionFilter::{Exact, Periodic};
        let blacklist = vec![Periodic {
            every: 1,
            offset: 0,
        }];
        let whitelist = match rule.preset {
            PlacementPreset::All => {
                return Ok(Self {
                    whitelist: vec![],
                    blacklist: vec![],
                })
            }
            PlacementPreset::First => vec![Exact(1)],
            PlacementPreset::Last => vec![Exact(-1)],
            PlacementPreset::Odd => vec![Periodic {
                every: 2,
                offset: 1,
            }],
            PlacementPreset::Even => vec![Periodic {
                every: 2,
                offset: 0,
            }],
            PlacementPreset::Every => {
                match rule
                    .every
                    .and_then(|every| i32::try_from(every).ok())
                    .filter(|every| *every > 0)
                {
                    Some(every) => vec![Periodic {
                        every,
                        offset: (-i64::from(rule.offset)).rem_euclid(i64::from(every)) as i32,
                    }],
                    None if allow_incomplete => vec![],
                    None => return Err("Every placement requires a positive interval.".into()),
                }
            }
            PlacementPreset::Custom => {
                let parse_list = |expression: &str| {
                    expression
                        .split(',')
                        .map(str::trim)
                        .filter(|token| !token.is_empty())
                        .map(PositionFilter::parse)
                        .filter(|filter| !allow_incomplete || filter.is_ok())
                        .collect::<Result<Vec<_>, _>>()
                };
                return Ok(Self {
                    whitelist: parse_list(&rule.whitelist)?,
                    blacklist: parse_list(&rule.blacklist)?,
                });
            }
        };
        Ok(Self {
            whitelist,
            blacklist,
        })
    }

    pub(crate) fn preview(rule: &CarPlacementRule) -> Self {
        // Ignore an incomplete token while the user types. Export uses strict parsing.
        Self::parse(rule, true).expect("preview placement accepts incomplete filters")
    }

    pub(crate) fn matches(&self, position: i64, count: i64) -> bool {
        let strongest = |filters: &[PositionFilter]| {
            filters
                .iter()
                .map(|filter| filter.strength(position, count))
                .max()
                .unwrap_or(0)
        };
        strongest(&self.whitelist) >= strongest(&self.blacklist)
    }
}

impl CarPlacementRule {
    pub fn expressions(&self) -> Result<(String, String), String> {
        let filters = PlacementFilters::parse(self, false)?;
        let expressions = |list: Vec<PositionFilter>| {
            list.into_iter()
                .map(PositionFilter::expression)
                .collect::<Vec<_>>()
                .join(",")
        };
        Ok((
            expressions(filters.whitelist),
            expressions(filters.blacklist),
        ))
    }
}
