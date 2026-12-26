-- Protocol 1. Only called with validated data by the private LuaJIT worker.
dofile("HeadlessWrapper.lua")
assert(build, "PoB2 failed to initialize")
-- 0.28.0 ships Maligaro's Extraction but omits its arm from incursionlimb.lua.
-- Supply only the missing base in this worker, for both import and XML reload.
-- PoB2 reads the ID, actual implicit and granted skill level from the item.
do
	local data = build.data
	local id, name = "Metadata/Items/MaligarosPerfectionArm", "Maligaro's Perfection"
	if not data.itemBases[id] and not data.itemBasesByName[name] then
		local base = {
			id = id, name = name, type = "Transcendent Limb", subType = "Transcendent Arm",
			tags = { default = true }, req = {}, implicitLines = {}, implicitModTypes = {},
		}
		data.itemBases[id] = base
		data.itemBasesByName[name] = { base }
	end
end

-- Reject a conversion dialog before a result from the preceding build can escape.
local function loadDisposable(xml)
	local previous = build.calcsTab
	if xml and xml ~= "" then loadBuildFromXML(xml, "Local snapshot") else newBuild() end
	assert(not __mainObject__.promptMsg and not main.popups[1], "Build requires review")
	assert(main.mode == "BUILD" and build.targetVersion == liveTargetVersion, "Unsupported build version")
	assert(build.calcsTab and build.calcsTab ~= previous, "Incomplete build load")
end

local function verifyEquipment(items, equipment)
	local active = {}
	for _, slot in pairs(items.slots) do
		local item = items.items[slot.selItemId]
		if item and item.uniqueID then active[item.uniqueID] = item end
	end
	for _, expected in ipairs(equipment) do
		if expected.inventoryId == "Chakra" then
			local name = items.runeSlotOrder[expected.x + 1]
			assert(name and items.activeItemSet[name].runeName == expected.baseType, "Rune was skipped")
		else
			assert(expected.id and active[expected.id], "Required item was skipped")
			active[expected.id] = nil
		end
	end
end

-- Follow the normal reimport path on a disposable build. Loading the selected
-- XML first retains its other sets, configuration and compatible skill choices.
function importCharacter(xml, character)
	loadDisposable(xml)
	-- PoB2 normally deletes an equipped item from *every* set, then updates
	-- any remaining item with a matching game ID in place. Detach just the
	-- active references and keep planned copies in other sets/specs intact.
	local items, protected = build.itemsTab, {}
	local function protect(id)
		if id and items.items[id] then protected[id] = items.items[id] end
	end
	for _, set in pairs(items.itemSets) do
		if set ~= items.activeItemSet then
			for name in pairs(items.slots) do
				if set[name] then protect(set[name].selItemId) end
			end
		end
	end
	for _, spec in pairs(build.treeTab.specList) do
		if spec ~= build.spec then
			for _, id in pairs(spec.jewels) do protect(id) end
		end
	end
	for _, slot in pairs(items.slots) do
		if protected[slot.selItemId] then slot:SetSelItemId(0) end
	end
	local ids = {}
	for id, item in pairs(protected) do
		ids[id], item.uniqueID = item.uniqueID, false
	end
	local tab = build.importTab
	tab.controls.charImportTreeClearJewels.state = true
	tab.controls.charImportItemsClearItems.state = true
	tab.controls.charImportItemsClearSkills.state = true
	tab.controls.charImportItemsIgnoreWeaponSwap.state = false
	-- Quest placeholders come from the new response. Keep explicit configuration
	-- inputs and other config sets, clear only the old imported placeholder.
	build.configTab.placeholder.configBossFaceBroken = nil
	tab:ImportPassiveTreeAndJewels(character)
	tab:ImportItemsAndSkills(character)
	for id, item in pairs(protected) do
		assert(items.items[id] == item, "An alternate set changed during import")
		item.uniqueID = ids[id]
	end
	runCallback("OnFrame")
	assert(not __mainObject__.promptMsg and not main.popups[1], "The imported build needs review")
	verifyEquipment(items, character.equipment)
	-- A missing level must not silently turn an ordinary skill into a level-20
	-- gem. Corroborate implicit attacks with the pinned weapon pair, and grants
	-- with the actual equipped skills. Supports can legitimately be unlevelled.
	local implicit = {}
	for set = 1, items:GetWeaponSetCount() do
		local mainItem = items.items[items.activeItemSet[weaponSetSlotName("Weapon 1", set)].selItemId]
		local offItem = items.items[items.activeItemSet[weaponSetSlotName("Weapon 2", set)].selItemId]
		local mainSkills, offSkills = itemLib.getDefaultSkills(mainItem, offItem)
		for _, gems in ipairs({ mainSkills, offSkills }) do
			for _, gem in ipairs(gems) do
				if gem then implicit[gem.name] = true end
			end
		end
	end
	for _, slot in pairs(items.slots) do
		local item = items.items[slot.selItemId]
		for _, grant in ipairs(item and item.grantedSkills or {}) do
			local skill = build.data.skills[grant.skillId]
			if skill and skill.fromItem then implicit[skill.name] = true end
		end
	end
	for _, gem in ipairs(character.skills) do
		local verified = implicit[gem.typeLine]
		for _, prop in ipairs(gem.properties or {}) do
			if prop.name == "Level" then verified = true end
		end
		assert(verified, "Missing active gem level")
	end
	for _, jewel in ipairs(character.jewels) do
		local nodeId = build.latestTree.jewelSlots[jewel.x + 1]
		local id = nodeId and build.spec.jewels[nodeId]
		assert(id and items.items[id] and items.items[id].uniqueID == jewel.id, "Jewel was skipped")
	end
	local expected = {}
	for _, id in ipairs(character.passives.hashes) do expected[id] = true end
	for _, list in pairs(character.passives.specialisations) do
		for _, id in ipairs(list) do
			local node = build.spec.allocNodes[id]
			-- Master at Arms has specialisations only available to a weapon set.
			local exclusive = node and node.isOnlyWeaponSet and node.ascendancyName == build.spec.curAscendClassName
			assert(node and node.type ~= "ClassStart" and node.type ~= "AscendClassStart"
				and (not node.ascendancyName or exclusive), "Invalid weapon-set passive")
			expected[id] = true
		end
	end
	for id, node in pairs(build.spec.allocNodes) do
		assert(expected[id] or node.type == "ClassStart" or node.type == "AscendClassStart"
			or node.isGrantedPassive or node.isFreeAllocate, "Unexpected retained passive")
	end
	assert(not string.find(tab.charImportStatus, "unrecognised", 1, true), "Unrecognised gems")
	return build:SaveDB("code")
end

function calculate(xml, includeLabels)
	loadDisposable(xml)
	runCallback("OnFrame")
	assert(not __mainObject__.promptMsg, __mainObject__.promptMsg)
	local env = build.calcsTab.mainEnv
	local output = build.calcsTab.mainOutput
	local main = env.player.mainSkill
	local skill = main.activeEffect.grantedEffect
	local flags = main.activeEffect.statSet and main.activeEffect.statSet.skillFlags
	local levels = {}
	local slots = {}
	local active = {}
	local mechanicWarning
	for name, item in pairs(env.player.itemList) do
		if item.baseName then
			if name == "Weapon 1" or name == "Weapon 2" then
				name = weaponSetSlotName(name, env.weaponSet)
			end
			active[name] = item.baseName
			levels[name] = item.requirements and item.requirements.level
		end
	end
	for name, slot in pairs(build.itemsTab.slots) do
		if slot.selItemId and slot.selItemId > 0 then
			local item = build.itemsTab.items[slot.selItemId]
			if item and build.itemsTab:IsItemValidForSlot(item, name) then
				slots[name] = item.baseName
				-- Stop warning automatically when upstream parses the implicit.
				if active[name] == "Maligaro's Perfection" then
					for _, line in ipairs(item.implicitModLines or {}) do
						if type(line.extra) == "string" and line.extra:find("additional Impale", 1, true) then
							mechanicWarning = "PoB2 omits the extra Impale extraction from Maligaro's Perfection."
						end
					end
				end
			end
		end
	end
	local stats = {
		life=output.Life, mana=output.Mana, dps=output.CombinedDPS or output.TotalDPS,
		armour=output.Armour, evasion=output.Evasion, energy_shield=output.EnergyShield,
		spirit=output.Spirit, spirit_unreserved=output.SpiritUnreserved,
		life_regen=output.LifeRegenRecovery, mana_regen=output.ManaRegenRecovery,
		life_leech_rate=output.LifeLeechRateTotal, mana_leech_rate=output.ManaLeechRateTotal,
		life_on_hit=output.LifeOnHit, mana_on_hit=output.ManaOnHit,
		strength=output.Str, dexterity=output.Dex,
		intelligence=output.Int, skill=skill.name, weapon_set=env.weaponSet,
		skill_id=skill.id, slots=slots, active_slots=active, level=build.characterLevel,
		item_levels=levels,
		mechanic_warning=mechanicWarning,
		skill_disabled=flags and flags.disable and (main.disableReason or "Skill disabled") or nil,
		required_strength=output.ReqStr or tonumber(output.ReqStrString),
		required_dexterity=output.ReqDex or tonumber(output.ReqDexString),
		required_intelligence=output.ReqInt or tonumber(output.ReqIntString),
		speed=output.MovementSpeedMod and (output.MovementSpeedMod-1)*100,
		effective_speed=output.EffectiveMovementSpeedMod and (output.EffectiveMovementSpeedMod-1)*100,
	}
	stats.mana_unreserved, stats.life_unreserved = output.ManaUnreserved, output.LifeUnreserved
	stats.mana_cost, stats.life_cost = output.ManaCost, output.LifeCost
	stats.mana_cost_per_second, stats.life_cost_per_second = output.ManaPerSecondCost, output.LifePerSecondCost
	for _, element in ipairs({"Fire", "Cold", "Lightning", "Chaos"}) do
		local key, field = element:lower(), element.."Resist"
		stats[key] = output[field]
		stats[key.."_uncapped"] = output[field.."Total"]
		stats[key.."_overcap"] = output[field.."OverCap"]
		-- CalcDefence exports the distance to the actual maximum, including cap modifiers.
		local missing = output["Missing"..field]
		if missing and stats[key] then stats[key.."_max"] = stats[key] + missing end
	end
	stats.class = build.spec.curClassName
	stats.tree = build.spec.treeVersion
	if includeLabels then
		stats.passive_names = {}
		for id, node in pairs(build.spec.allocNodes) do
			stats.passive_names[tostring(id)] = node.name
		end
	end
	return stats
end

-- Only the progression worker requests tree paths and support metadata.
-- All rules and effects below are read from the same PoB2 instance as the measurements.
local function ordinary(node)
	return (node.type == "Normal" or node.type == "Notable")
		and not (node.alloc or node.ascendancyName or node.isOnlyWeaponSet or node.isMultipleChoice
		or node.isMultipleChoiceOption or node.isMultipleChoiceVariant or node.variantRequirement
		or node.unlockConstraint or node.containJewelSocket or node.expansionJewel
		or (node.intuitiveLeapLikesAffecting and #node.intuitiveLeapLikesAffecting > 0))
end

local function paths(info, options)
	local spec = build.spec
	local wanted = {}
	for _, id in ipairs(options.nodes or {}) do wanted[id] = true end
	info.paths, info.nodes = {}, {}
	for id, target in pairs(spec.nodes) do
		if ordinary(target) and target.path and (wanted[id] or target.pathDist <= options.radius) then
			local path = spec:GetAllocationPath(target, 0)
			if path and #path > 0 and path.root and not path.root.ascendancyName then
				local route = {}
				for i = #path, 1, -1 do
					local node = path[i]
					if not ordinary(node) then break end
					local key = tostring(node.id)
					info.nodes[key] = info.nodes[key] or {
						name=node.name, attribute=not not node.isAttribute, notable=node.type == "Notable",
						effect=table.concat(node.stats or {}, " / "),
					}
					table.insert(route, node.id)
				end
				if #route == #path then
					info.paths[tostring(id)] = {root=path.root.id, route=route}
				end
			end
		end
	end
end

local function families(gem)
	local ids = {}
	if gem and gem.grantedEffect then
		for _, name in ipairs(gem.grantedEffect.gemFamily or {}) do ids[name] = true end
		if gem.gemFamily then ids[gem.gemFamily] = true end
		ids[gem.grantedEffect.id] = true
	end
	return ids
end

local function discover(info, main, instance)
	local gem = instance.gemData
	local effect = gem.grantedEffect
	info.levels, info.supports, info.tags = {}, {}, {}
	for k, v in pairs(gem.tags or {}) do if v then info.tags[k] = true end end
	if not instance.corrupted and not instance.fromItem and not instance.fromTree then
		for level = math.max(instance.level + 1, gem.Tier or 1), gem.naturalMaxLevel or 0 do
			local stats = effect.levels[level]
			if stats and stats.levelRequirement then
				local required = stats.levelRequirement
				info.levels[tostring(level)] = {
					level=required,
					strength=calcLib.getGemStatRequirement(required, gem.reqStr, false),
					dexterity=calcLib.getGemStatRequirement(required, gem.reqDex, false),
					intelligence=calcLib.getGemStatRequirement(required, gem.reqInt, false),
				}
			end
		end
	end
	local seen = {}
	for id, entry in pairs(data.gems) do
		local mod = entry.grantedEffect
		if entry.gemType == "Support" and mod and mod.support and not mod.hidden
				and entry.Tier and entry.Tier > 0 and entry.naturalMaxLevel == 1
				and calcLib.canGrantedEffectSupportActiveSkill(mod, main) then
			if seen[entry.name] then
				info.supports[entry.name] = nil
			else
				seen[entry.name] = true
				info.supports[entry.name] = {
					gemId=id, variantId=entry.variantId, skillId=mod.id, tier=entry.Tier,
					families=families(entry), description=mod.description,
					level=mod.levels[1] and mod.levels[1].levelRequirement,
				}
			end
		end
	end
end

function progression(options)
	local env = build.calcsTab.mainEnv
	local main = env.player.mainSkill
	local source = main.activeEffect.srcInstance
	local group = build.skillsTab.socketGroupList[env.mainSocketGroup]
	local info = {
		group=env.mainSocketGroup, support_count=0, supported={}, families={}, allocated={}, allocated_names={},
		tree_version=build.spec.treeVersion, points_used=build.spec:CountAllocNodes(),
	}
	for id, node in pairs(build.spec.allocNodes) do
		info.allocated[tostring(id)] = node.isAttribute and node.dn or true
		info.allocated_names[tostring(id)] = node.name
	end
	for _, entry in ipairs(env.requirementsTableGems or {}) do
		local gem = entry.sourceGem
		if gem and (gem.reqLevel or 0) > (info.required_level or 0) then
			info.required_level = gem.reqLevel
			info.required_by = gem.nameSpec
		end
	end
	if options.radius then paths(info, options) end
	if not (group and group.gemList and source and source.gemData and source == group.gemList[1])
			or source.fromItem or source.fromTree or source.fromNode then
		return info
	end
	info.gem_id, info.gem_level = source.gemData.id, source.level
	info.required_level = math.max(info.required_level or 0, source.reqLevel or 0)
	for i, instance in ipairs(group.gemList) do
		if i > 1 then
			info.support_count = info.support_count + 1
			for key, _ in pairs(families(instance.gemData)) do info.families[key] = true end
		end
	end
	-- Presence in a socket alone does not mean this skill actually receives the support.
	for _, effect in ipairs(main.effectList) do
		if effect.gemData and effect.grantedEffect.support and not effect.superseded then
			info.supported[effect.gemData.id] = true
		end
	end
	if options.radius then discover(info, main, source) end
	return info
end
