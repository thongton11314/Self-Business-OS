# shellcheck shell=bash disable=SC2034
# Shared settings for the hosting scripts. Sourced, not executed.

# ICP confidential (AMD SEV-SNP) application subnet. Node operators cannot read
# canister memory here. Checked against the ICP dashboard API on 2026-12-11:
# subnet_specialization = "confidential", 7 nodes. Re-check before creating
# production canisters: https://dashboard.internetcomputer.org/subnet/re2t4-faa75-v3vhk-kdmdr-uyrkl-aik2l-ixd6u-p3fyr-zlfkc-6c5af-zae
SEV_SUBNET="re2t4-faa75-v3vhk-kdmdr-uyrkl-aik2l-ixd6u-p3fyr-zlfkc-6c5af-zae"

CANISTERS=(directory organization files frontend)
BACKEND_CANISTERS=(directory organization files)

# 1T cycles = 1 XDR (about $1.35 in Dec 2026). $2/month is about 1.45T cycles.
STAGING_MONTHLY_CYCLES_CAP_DEFAULT=1450000000000
