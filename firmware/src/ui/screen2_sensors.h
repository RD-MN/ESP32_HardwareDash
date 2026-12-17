#ifndef SCREEN2_SENSORS_H
#define SCREEN2_SENSORS_H

#include "../config.h"
#include <ArduinoJson.h>
#include <lvgl.h>

class Screen2Sensors {
public:
    lv_obj_t* init();
    void update_rows(JsonArrayConst rows);

private:
    struct Row {
        lv_obj_t* container = nullptr;
        lv_obj_t* name_lbl = nullptr;
        lv_obj_t* val_lbl = nullptr;
    };

    lv_obj_t* screen_ = nullptr;
    lv_obj_t* list_ = nullptr;
    lv_obj_t* empty_lbl_ = nullptr;
    Row rows_[MAX_S2_ROWS]{};
    uint8_t active_rows_ = 0;
};

#endif // SCREEN2_SENSORS_H
