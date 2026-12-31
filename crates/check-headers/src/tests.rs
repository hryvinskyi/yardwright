use super::*;

/// The lines that are told to be wrong in a file with this `content`, 0 for the file itself, when
/// `allow` is allowed.
fn wrong(content: &str, allow: &[&str]) -> Vec<u32> {
    let lines: Vec<_> = content.lines().map(str::to_owned).collect();
    let allow: Vec<_> = allow.iter().map(|licence| (*licence).to_owned()).collect();
    let faults = faults(&lines, &allow).into_iter();
    faults.map(|(line, _)| line.unwrap_or(0)).collect()
}

#[test]
fn a_file_passes_when_every_licence_it_names_is_allowed_word_for_word() {
    let mit = ["MIT"];
    let either = ["MIT OR Apache-2.0", "(MIT AND GPL-2.0+)"];
    for (content, allow, lines) in [
        ("// SPDX-License-Identifier: MIT", &mit[..], &[][..]),
        ("\n\n/* SPDX-License-Identifier:MIT*/\n", &mit, &[]),
        ("<!-- SPDX-License-Identifier: MIT --> ?>", &mit, &[]),
        ("(* SPDX-License-Identifier: MIT *)", &mit, &[]),
        ("SPDX-License-Identifier: MIT  OR Apache-2.0", &either, &[]),
        (
            "/* SPDX-License-Identifier: (MIT AND GPL-2.0+) */",
            &either,
            &[],
        ),
        ("# SPDX-License-Identifier: MIT OR Apache-2.0", &mit, &[1]),
        ("# SPDX-License-Identifier: MIT", &either, &[1]),
        ("# SPDX-License-Identifier: MIT/Apache-2.0", &mit, &[1]),
        ("# SPDX-License-Identifier: mit", &mit, &[1]),
        (
            "# SPDX-License-Identifier: MIT\n# SPDX-License-Identifier: GPL-3.0-only",
            &mit,
            &[2],
        ),
        ("fn refund() {}", &mit, &[0]),
        ("", &mit, &[0]),
        ("/* SPDX-License-Identifier: */", &mit, &[0]),
    ] {
        assert_eq!(wrong(content, allow), lines, "{content}");
    }
}
