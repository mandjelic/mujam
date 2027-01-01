-- Written by Mujam. Picks the Arabic subtitles of a video that has several, while the profile for Mujam is active.
-- The option slang is not enough: mpv puts a file beside the video and the reader's own languages before it.

local options = require("mp.options")

-- Arabic and its varieties in ISO 639-3. YouTube adds more to the code, as in ar-SA.
local CODES = {}
for code in ("ar ara arb arz apc ajp acm acw acx acy ary arq aeb afb ars abh abv adf aao auz avl ayh ayl ayn ayp "
    .. "apd pga shu ssh"):gmatch("%a+") do
    CODES[code] = true
end

local function is_arabic(track)
    if track.lang and track.lang ~= "und" then
        return CODES[track.lang:lower():match("^%a+")] == true
    end
    local title = track.title or ""
    return title:lower():find("arabic", 1, true) ~= nil or title:find("العربية", 1, true) ~= nil
end

--- A lower number is better: signs and songs alone come last, and plain "ar" before a variety.
local function rank(track)
    return (track.forced and 1000 or 0) + #(track.lang or "")
end

mp.add_hook("on_preloaded", 50, function()
    local list = { profiles = "", active = "" }
    options.read_options(list, "subs2srs_profiles")
    -- With another value than "auto", the reader has chosen a track or wants none.
    if list.active ~= "mujam" or mp.get_property("options/sid") ~= "auto" then
        return
    end
    local best
    for _, track in ipairs(mp.get_property_native("track-list")) do
        if track.type == "sub" and is_arabic(track) and (not best or rank(track) < rank(best)) then
            best = track
        end
    end
    if best then
        mp.set_property("file-local-options/sid", best.id)
    end
end)
