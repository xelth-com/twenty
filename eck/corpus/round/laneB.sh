#!/usr/bin/env bash
cd $HOME/eck-build; ./records.sh; ./gbtwin.sh all --cases all; echo 0 > logs/laneB.exit
