property seen : ""
on walk(e, depth)
	tell application "System Events"
		try
			set line_ to (depth as text) & " " & (role of e)
			try
				set line_ to line_ & " name=" & (name of e)
			end try
			set found to missing value
			repeat with a in (get actions of e)
				set d to description of a
				set line_ to line_ & " [" & d & "]"
				if d is "Allow" then set found to contents of a
			end repeat
			set seen to seen & line_ & linefeed
			if found is not missing value then
				perform found
				return true
			end if
			repeat with c in (get UI elements of e)
				if my walk(contents of c, depth + 1) then return true
			end repeat
		on error m
			set seen to seen & (depth as text) & " error " & m & linefeed
		end try
	end tell
	return false
end walk
on run
	tell application "System Events" to set all_ to windows of (first process whose bundle identifier is "com.apple.notificationcenterui")
	repeat with w in all_
		if walk(contents of w, 0) then return seen & "ALLOWED"
	end repeat
	error "no Allow control:" & linefeed & seen
end run
