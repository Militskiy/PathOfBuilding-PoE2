-- The host knows how to load signed Lua source. It knows no game mechanics.
local source, codec = ...
local compile = loadstring
local tree = {}
arg, package = {}, nil
local startupError
print = function(message)
	if not build and __mainObject__ and __mainObject__.promptMsg then startupError = message end
end
os = { time = os.time, date = os.date, difftime = os.difftime, clock = os.clock, getenv = function() end }
io = { read = function() end }

-- PassiveTree reads source as text first. Only the exact bytes of a known tree
-- may subsequently be compiled. No XML, item text or API data is executable.
function io.open(name, mode)
	if mode and mode ~= "r" and mode ~= "rb" then return nil, "read-only" end
	if not name:match("^TreeData/[%d_]+/tree%.lua$") then return nil, "No such file or directory" end
	local bytes = source("src/" .. name)
	if not bytes then return nil, "missing tree" end
	tree[bytes] = name
	return { read = function(_, format) assert(format == "*a") return bytes end, close = function() end }
end

load = nil
function loadstring(bytes)
	local name = tree[bytes]
	if not name then return nil, "unverified source" end
	return compile(bytes, "@" .. name)
end

local function module(path)
	local bytes = source(path)
	if not bytes then return nil, "missing module " .. path end
	return assert(compile((bytes:gsub("^#[^\n]*", "")), "@" .. path))
end

-- ImportTab constructs this class even in headless mode. The upstream OAuth
-- module and updater are excluded from the pack. Rust owns every request.
function loadfile(name)
	if name == "Classes/PoEAPI.lua" then
		return function()
			local api = newClass("PoEAPI")
			function api:PoEAPI() return self end
			function api:ValidateAuth(callback) callback(false, false) end
		end
	end
	return module("src/" .. name:gsub("^%./", ""))
end
function dofile(name)
	local result = assert(loadfile(name))()
	if name == "Launch.lua" then
		launch.CheckForUpdate = function() end
		launch.DownloadPage = function() error("Network disabled in calculator") end
	elseif name == "HeadlessWrapper.lua" and startupError then
		error(startupError)
	end
	return result
end

local loaded = { jit = jit, bit = bit, ["lua-utf8"] = string, base64 = codec }
function require(name)
	if loaded[name] then return loaded[name] end
	assert(name:match("^[%w_%.%-]+$"), "invalid module")
	local stem = name:gsub("%.", "/")
	local chunk = module("runtime/lua/" .. stem .. ".lua")
		or module("runtime/lua/" .. stem .. "/init.lua")
		or module("src/" .. stem .. ".lua")
	assert(chunk, "module unavailable " .. name)
	loaded[name] = true
	loaded[name] = chunk(name) or true
	return loaded[name]
end
assert(module("bridge.lua"))()
assert(type(calculate) == "function" and type(importCharacter) == "function", "incompatible bridge")
return jit.version
