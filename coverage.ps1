# Fails when the tests cover less than 90% of the lines. Needs cargo-llvm-cov.
Set-Location (Join-Path $PSScriptRoot '..')
cargo llvm-cov -p rexkit-jukebox --fail-under-lines 90 @args
exit $LASTEXITCODE
