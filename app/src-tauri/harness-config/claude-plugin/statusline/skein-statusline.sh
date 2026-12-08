#!/bin/sh
# Skein status line wrapper (#900). Claude Code runs this as its
# statusLine command (injected per session through `claude --settings`).
# It forwards the rate limits to Skein on the side and runs the user's own
# status line command unchanged. Always exits 0; never delays the line.
input=$(cat)

# The user's own status line, resolved by Skein at spawn.
if [ -n "$SKEIN_USER_STATUSLINE" ]; then
	printf '%s' "$input" | sh -c "$SKEIN_USER_STATUSLINE"
fi

# Side channel: at most one POST per 10 s per harness, in the background.
case "$input" in
*'"rate_limits"'*)
	if [ -n "$SKEIN_REVIEW_URL" ] && [ -n "$SKEIN_REVIEW_TOKEN" ]; then
		stamp="${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/skein-plan-usage-$(printf '%s' "$SKEIN_HARNESS_ID" | tr -c 'A-Za-z0-9_-' '_')"
		now=$(date +%s)
		last=$(cat "$stamp" 2>/dev/null || echo 0)
		case "$last" in *[!0-9]* | '') last=0 ;; esac
		if [ $((now - last)) -ge 10 ]; then
			printf '%s' "$now" >"$stamp" 2>/dev/null
			printf '%s' "$input" | curl -fsS -m 3 -o /dev/null -X POST \
				-H 'Content-Type: application/json' \
				-H "Authorization: Bearer $SKEIN_REVIEW_TOKEN" \
				-H "X-Skein-Harness: $SKEIN_HARNESS_ID" \
				--data-binary @- "${SKEIN_REVIEW_URL%/mcp}/api/harness/plan-usage" \
				>/dev/null 2>&1 &
		fi
	fi
	;;
esac
exit 0
