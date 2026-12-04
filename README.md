# Estimating the Direct Impact of Influenza Vaccination and Vaccine-Averted Illnesses Using an Extended Static Compartmental Model

[![License](https://img.shields.io/badge/license-Apache_2.0_license-brightgreen)](LICENSE)

## Overview

This repository contains a Microsoft Excel tool with supporting R scripts to estimate the direct impact of influenza vaccination. The tool is an extension of the static compartmental model originally developed by [Kostova et al.](https://journals.plos.org/plosone/article?id=10.1371/journal.pone.0066312), and builds on previous work documented in the background chapter of the [WHO Burden of Disease manual](https://iris.who.int/items/2127667f-e01c-4b69-b902-cc14db08f297) and [earlier versions](https://github.com/ChiedzaWHO/Influenza-Burden-Burden-Averted) of the tool.

A manuscript describing this extended tool is currently under development. This page will be updated with the citation once it is available.

### Web version (no Excel or R required)

The [`webapp/`](webapp) folder contains a browser version of the tool that is deployed as a static GitHub Pages site by [`.github/workflows/pages.yml`](.github/workflows/pages.yml) (enable it under **Settings → Pages → Source: GitHub Actions**). The model, including the Monte Carlo uncertainty intervals that otherwise require R, is written in Rust and compiled to WebAssembly, so it runs entirely in the browser and no data leaves your computer.

- Run locally: `cd webapp && ./build.sh serve`, then open http://localhost:8000 (requires Rust with the `wasm32-unknown-unknown` target and Python 3).
- Validate against the original R scripts: `cd webapp && ./validation/run_all.sh` (requires R with `dplyr` and `tibble`). Point estimates match the R script to floating-point precision; Monte Carlo intervals agree within simulation error (a different random number generator is used).
- Validate against the Excel workbook itself: `python3 webapp/validation/excel_reference.py <case.json> [--patch-known-issues]` (requires `pycel`) recalculates the workbook with a formula engine, emulating the macros, and compares the monthly table, Results tab and scenario outputs cell by cell. They match exactly except where the workbook is internally inconsistent, where the web version follows the R script: (1) the first month of season 1 splits vaccinated people using season-0 VE, shifting results by about 1-2% when season-0 and season-1 VE differ; (2) and (3) when season-0 inputs are entered manually, some sheets still use the default season-0 VE and coverage. With those cells corrected (`--patch-known-issues`) the workbook and web version agree to about 1e-15. The workbook's Results tab also cannot report a partial final season (e.g. 30 months); the web version does.

### Enabling Solver (required before first use)

This tool uses Excel's **Solver add-in** through VBA. You must enable Solver
AND add a VBA reference to it before the tool will run. This is a one-time setup.

#### Windows

**Step 1 — Enable the Solver add-in**
1. Open Excel.
2. Go to **File → Options → Add-ins**.
3. At the bottom, next to "Manage: Excel Add-ins", click **Go...**
4. Check the box for **Solver Add-in**, then click **OK**.
   (You should now see "Solver" on the **Data** tab in the ribbon.)
   
**Step 2 — Add the Solver reference in VBA**

First, show the Developer tab (one-time):
1. Go to **File → Options → Customize Ribbon**.
2. On the right side, under "Main Tabs", check the box for **Developer**.
3. Click **OK**.

Open the VBA editor and add the reference:
4. Click the **Developer** tab in the ribbon.
5. Click **Visual Basic** (the first button on the far left).
6. In the VBA editor menu, go to **Tools → References...**
7. Scroll down and check the box for **Solver**.
8. Click **OK**.

#### Mac

**Step 1 — Enable the Solver add-in**
1. Open Excel.
2. Go to **Tools → Excel Add-ins** (in the top menu bar).
3. Check **Solver Add-in**, then click **OK**.
   (You should now see "Solver" on the **Data** tab.)

**Step 2 — Add the Solver reference in VBA**
1. Go to **Tools → Macro → Visual Basic Editor**
2. Once VBA editor is opened, go to **Tools → References...**
3. Check the box for **Solver** and click **OK**.

You're now ready to run the tool.


### Running the tool

1. Download the repository by clicking the green **Code** button and selecting **Download ZIP**. Extract the folder to a location on your machine.
2. Open `Phase 2 data input tool_final.xlsm`. When opening the tool, click **Enable Content** if prompted.
3. On the **Inputs** tab, follow the instructions to enter the required model parameters.
   - After completing all required inputs, click the **Run model** button.
   - The results will populate on the **Results** tab.
   - To generate confidence intervals for the results, the model must be run in R. Before proceeding, save the Excel file (**do not change the file name**) and close it.
4. Open the R project file `Averted_Illness_PhaseII.Rproj` to launch RStudio.
5. In RStudio, open `Avert_Illness_Calculation.R` and run the entire script. Results will automatically export to `Phase 2 data input tool_final.xlsm`.
6. *(Optional)* On the **Scenarios** tab, follow the instructions to input data for modeling different vaccine coverage and deployment scenarios.
   - After completing all required inputs, click the **Run scenarios** button.
   - The results will populate on the **Scenario Results** tab.

> **Tip:** Use the **Clear inputs** button at any time to reset inputs.

### Disclaimer

The conclusions, findings, and opinions expressed by authors contributing to this article do not necessarily reflect the official position of the U.S. Department of Health and Human Services, the Public Health Service, the Centers for Disease Control and Prevention, or the authors' affiliated institutions.

### Contact information

**Young Moo (Daniel) Yoo, MSPH**  
Situational Awareness and Modeling (SAM) Team  
Global Influenza Branch (GIB)  
Influenza Division (ID)  
National Center for Immunization and Respiratory Diseases (NCIRD)  
Centers for Disease Control and Prevention (CDC)  

Work address: 602 Webb Gin House Rd, Lawrenceville, GA 30045  
Work email: <opp8@cdc.gov>  

## Public Domain Standard Notice
This repository constitutes a work of the United States Government and is not
subject to domestic copyright protection under 17 USC § 105. This repository is in
the public domain within the United States, and copyright and related rights in
the work worldwide are waived through the [CC0 1.0 Universal public domain dedication](https://creativecommons.org/publicdomain/zero/1.0/).
All contributions to this repository will be released under the CC0 dedication. By
submitting a pull request you are agreeing to comply with this waiver of
copyright interest.

## License Standard Notice
The repository utilizes code licensed under the terms of the Apache Software
License and therefore is licensed under ASL v2 or later.

This source code in this repository is free: you can redistribute it and/or modify it under
the terms of the Apache Software License version 2, or (at your option) any
later version.

This source code in this repository is distributed in the hope that it will be useful, but WITHOUT ANY
WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A
PARTICULAR PURPOSE. See the Apache Software License for more details.

You should have received a copy of the Apache Software License along with this
program. If not, see http://www.apache.org/licenses/LICENSE-2.0.html

The source code forked from other open source projects will inherit its license.

## Privacy Standard Notice
This repository contains only non-sensitive, publicly available data and
information. All material and community participation is covered by the
[Disclaimer](https://github.com/CDCgov/template/blob/main/DISCLAIMER.md)
and [Code of Conduct](https://github.com/CDCgov/template/blob/main/code-of-conduct.md).
For more information about CDC's privacy policy, please visit [http://www.cdc.gov/other/privacy.html](https://www.cdc.gov/other/privacy.html).

## Contributing Standard Notice
Anyone is encouraged to contribute to the repository by [forking](https://help.github.com/articles/fork-a-repo)
and submitting a pull request. (If you are new to GitHub, you might start with a
[basic tutorial](https://help.github.com/articles/set-up-git).) By contributing
to this project, you grant a world-wide, royalty-free, perpetual, irrevocable,
non-exclusive, transferable license to all users under the terms of the
[Apache Software License v2](http://www.apache.org/licenses/LICENSE-2.0.html) or
later.

All comments, messages, pull requests, and other submissions received through
CDC including this GitHub page may be subject to applicable federal law, including but not limited to the Federal Records Act, and may be archived. Learn more at [http://www.cdc.gov/other/privacy.html](http://www.cdc.gov/other/privacy.html).

## Records Management Standard Notice
This repository is not a source of government records, but is a copy to increase
collaboration and collaborative potential. All government records will be
published through the [CDC web site](http://www.cdc.gov).

## Additional Standard Notices
Please refer to [CDC's Template Repository](https://github.com/CDCgov/template) for more information about [contributing to this repository](https://github.com/CDCgov/template/blob/main/CONTRIBUTING.md), [public domain notices and disclaimers](https://github.com/CDCgov/template/blob/main/DISCLAIMER.md), and [code of conduct](https://github.com/CDCgov/template/blob/main/code-of-conduct.md).
