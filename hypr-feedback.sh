#!/usr/bin/env bash
set -euo pipefail

CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/omarchy-emwave"
ORIG_FILE="$CACHE_DIR/hypr-orig.env"
CONFIG_FILE="${XDG_CONFIG_HOME:-$HOME/.config}/omarchy/emwave-settings.json"

mkdir -p "$CACHE_DIR" "$(dirname "$CONFIG_FILE")"

# Convert Hyprland's AARRGGBB hex (from `hyprctl getoption`) to `rgba(RRGGBBAA)`
aarrggbb_to_rgba() {
  local hex="${1#0x}"
  if [[ "${#hex}" -eq 8 ]]; then
    printf 'rgba(%s%s)' "${hex:2:6}" "${hex:0:2}"
  else
    printf 'rgba(ff9f0aff)'
  fi
}

snapshot_orig() {
  if [[ -f "$ORIG_FILE" ]]; then
    return 0
  fi
  local border shadow_en shadow_col shadow_rng
  border=$(hyprctl getoption general:col.active_border 2>/dev/null | awk '/gradient data:/ {print $3; exit}')
  shadow_en=$(hyprctl getoption decoration:shadow:enabled 2>/dev/null | awk '/bool:/ {print $2; exit}')
  shadow_col=$(hyprctl getoption decoration:shadow:color 2>/dev/null | awk '/gradient data:/ {print $3; exit}')
  shadow_rng=$(hyprctl getoption decoration:shadow:range 2>/dev/null | awk '/int:/ {print $2; exit}')

  border="${border:-ffff9f0a}"
  shadow_en="${shadow_en:-false}"
  shadow_col="${shadow_col:-ee1a1a1a}"
  shadow_rng="${shadow_rng:-4}"

  cat > "$ORIG_FILE" <<EOF
ORIG_BORDER="$border"
ORIG_SHADOW_ENABLED="$shadow_en"
ORIG_SHADOW_COLOR="$shadow_col"
ORIG_SHADOW_RANGE="$shadow_rng"
EOF
}

restore_orig() {
  if [[ ! -f "$ORIG_FILE" ]]; then
    return 0
  fi
  # shellcheck disable=SC1090
  source "$ORIG_FILE"
  local b_rgba g_rgba
  b_rgba=$(aarrggbb_to_rgba "$ORIG_BORDER")
  g_rgba=$(aarrggbb_to_rgba "$ORIG_SHADOW_COLOR")
  hyprctl eval "hl.config({ general = { col = { active_border = \"${b_rgba}\" } }, group = { col = { border_active = \"${b_rgba}\" } }, decoration = { shadow = { enabled = ${ORIG_SHADOW_ENABLED}, color = \"${g_rgba}\", range = ${ORIG_SHADOW_RANGE} } } })" \
    >/dev/null 2>&1 || true
  rm -f "$ORIG_FILE"
}

cmd="${1:-}"
case "$cmd" in
  apply)
    zone="${2:-idle}"
    border_en="${3:-0}"
    glow_en="${4:-0}"
    glow_range="${5:-24}"

    if ! [[ "$glow_range" =~ ^[0-9]+$ ]]; then
      glow_range=24
    fi
    (( glow_range < 8 )) && glow_range=8
    (( glow_range > 40 )) && glow_range=40

    if [[ "$border_en" != "1" && "$glow_en" != "1" ]]; then
      restore_orig
      exit 0
    fi

    snapshot_orig
    # shellcheck disable=SC1090
    source "$ORIG_FILE"

    orig_b_rgba=$(aarrggbb_to_rgba "$ORIG_BORDER")
    orig_g_rgba=$(aarrggbb_to_rgba "$ORIG_SHADOW_COLOR")

    case "$zone" in
      green)
        b_rgba="rgba(3cd26eff)"
        g_rgba="rgba(3cd26ecc)"
        ;;
      blue)
        b_rgba="rgba(50a0ffff)"
        g_rgba="rgba(50a0ffcc)"
        ;;
      red)
        b_rgba="rgba(eb5555ff)"
        g_rgba="rgba(eb5555cc)"
        ;;
      *)
        # Soft neutral cyan while warming up so toggles give immediate visual feedback
        b_rgba="rgba(55b4d4ff)"
        g_rgba="rgba(55b4d499)"
        ;;
    esac

    if [[ "$border_en" == "1" ]]; then
      target_border="$b_rgba"
    else
      target_border="$orig_b_rgba"
    fi

    if [[ "$glow_en" == "1" ]]; then
      target_shadow_en="true"
      target_shadow_col="$g_rgba"
      target_shadow_rng="$glow_range"
    else
      target_shadow_en="$ORIG_SHADOW_ENABLED"
      target_shadow_col="$orig_g_rgba"
      target_shadow_rng="$ORIG_SHADOW_RANGE"
    fi

    hyprctl eval "hl.config({ general = { col = { active_border = \"${target_border}\" } }, group = { col = { border_active = \"${target_border}\" } }, decoration = { shadow = { enabled = ${target_shadow_en}, color = \"${target_shadow_col}\", range = ${target_shadow_rng} } } })" \
      >/dev/null 2>&1 || true
    ;;

  restore)
    restore_orig
    ;;

  load-config)
    if [[ -f "$CONFIG_FILE" ]]; then
      cat "$CONFIG_FILE"
    else
      echo '{}'
    fi
    ;;

  save-config)
    mon="${2:-0}"
    bor="${3:-1}"
    glw="${4:-1}"
    rng="${5:-24}"
    led="${6:-1}"
    lvl="${7:-2}"
    dem="${8:-0}"
    printf '{"monitoring":%s,"borderEnabled":%s,"glowEnabled":%s,"glowRange":%d,"ledSync":%s,"challengeLevel":%d,"demoMode":%s}\n' \
      "$([[ "$mon" == "1" ]] && echo true || echo false)" \
      "$([[ "$bor" == "1" ]] && echo true || echo false)" \
      "$([[ "$glw" == "1" ]] && echo true || echo false)" \
      "$rng" \
      "$([[ "$led" == "1" ]] && echo true || echo false)" \
      "$lvl" \
      "$([[ "$dem" == "1" ]] && echo true || echo false)" \
      > "$CONFIG_FILE"
    ;;

  *)
    echo "Usage: $0 {apply <zone> <border> <glow> <range> | restore | load-config | save-config ...}" >&2
    exit 1
    ;;
esac
