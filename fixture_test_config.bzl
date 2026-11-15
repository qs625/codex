"""The fixture configuration is entered only through explicit test/lint roots."""

_SETTING = "//:fixture_test_support"

def _fixture_transition_impl(settings, attr):
    return {
        _SETTING: settings[_SETTING] or attr.fixture_test_support,
    }

fixture_transition = transition(
    implementation = _fixture_transition_impl,
    inputs = [_SETTING],
    outputs = [_SETTING],
)

def _fixture_lint_anchor_impl(ctx):
    return [ctx.attr.actual[0][DefaultInfo]]

fixture_lint_anchor = rule(
    implementation = _fixture_lint_anchor_impl,
    attrs = {
        "actual": attr.label(mandatory = True, cfg = fixture_transition),
        "fixture_test_support": attr.bool(default = True),
        "_allowlist_function_transition": attr.label(
            default = "@bazel_tools//tools/allowlists/function_transition_allowlist",
        ),
    },
)
