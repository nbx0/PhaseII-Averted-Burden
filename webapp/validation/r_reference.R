#!/usr/bin/env Rscript
# Runs the ORIGINAL R/Avert_Illness_Calculation.R (unmodified simulation and
# output code) on a monthly model table exported by `avb export`, and writes
# `result_final` in long format for comparison with the Rust engine.
#
# usage: Rscript r_reference.R <export.csv> <nsim> <out.csv>
# Requires dplyr and tibble.

args <- commandArgs(trailingOnly = TRUE)
stopifnot(length(args) == 3)
export_csv <- normalizePath(args[1])
nsim_arg <- as.integer(args[2])
out_csv <- args[3]

file_arg <- grep("^--file=", commandArgs(trailingOnly = FALSE), value = TRUE)
here <- dirname(normalizePath(sub("^--file=", "", file_arg)))
rdir <- normalizePath(file.path(here, "..", "..", "R"))

suppressPackageStartupMessages({
  library(dplyr)
  library(tibble)
})

# Shim: the original script reads the workbook's Export sheet.
read_excel <- function(path, sheet) {
  as_tibble(read.csv(export_csv, na.strings = c("", "NA"), stringsAsFactors = FALSE,
                     check.names = FALSE))
}

lines <- readLines(file.path(rdir, "Avert_Illness_Calculation.R"))
start <- grep("^##### Simulation Prep", lines)
end <- grep("^# export results", lines) - 1
body <- lines[start:end]
body <- sub("^nsim <- 5000", paste0("nsim <- ", nsim_arg), body)

old <- setwd(rdir)
source("HelperFunction.R")
source("AbsenceVaxFunction.R")
source("PresenceVaxFunction.R")
setwd(old)

start.time <- Sys.time()
suppressWarnings(eval(parse(text = body)))

rf <- as.data.frame(result_final)
rf$year <- as.character(rf$year)
metrics <- unique(sub("_(mean|lcl|ucl|param)$", "", setdiff(names(rf), "year")))
out <- do.call(rbind, lapply(seq_len(nrow(rf)), function(i) {
  do.call(rbind, lapply(metrics, function(m) {
    g <- function(s) {
      nm <- paste0(m, "_", s)
      if (nm %in% names(rf)) rf[[nm]][i] else NA
    }
    data.frame(year = rf$year[i], metric = m, mean = g("mean"), lcl = g("lcl"),
               ucl = g("ucl"), param = g("param"))
  }))
}))
write.csv(out, out_csv, row.names = FALSE)
cat("R reference done in", format(Sys.time() - start.time), "\n")
